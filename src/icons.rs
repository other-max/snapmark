//! Toolbar icons: small symbolic SVGs (drawn in one colour; libcosmic recolours them
//! to match the theme).

use cosmic::widget::icon;

const HEAD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##;

fn svg(body: &str) -> icon::Handle {
    let mut h = icon::from_svg_bytes(format!("{HEAD}{body}</svg>").into_bytes());
    h.symbolic = true;
    h
}

pub fn select() -> icon::Handle {
    svg(r##"<path d="M6 3 L6 19 L10 15 L13 21 L15.5 20 L12.5 14 L18 14 Z" fill="#000"/>"##)
}
pub fn arrow() -> icon::Handle {
    svg(r##"<path d="M4 20 L19 5"/><path d="M10 5 L19 5 L19 14" />"##)
}
pub fn line() -> icon::Handle {
    svg(r##"<path d="M4 20 L20 4"/>"##)
}
pub fn rect() -> icon::Handle {
    svg(r##"<rect x="3.5" y="5.5" width="17" height="13" rx="1"/>"##)
}
pub fn xbox() -> icon::Handle {
    svg(r##"<rect x="3.5" y="5.5" width="17" height="13" rx="1"/><path d="M3.5 5.5 L20.5 18.5 M20.5 5.5 L3.5 18.5"/>"##)
}
/// Numbered step marker with its pointer.
pub fn step() -> icon::Handle {
    // Filled marker with a "1" cut out, and its pointer tail.
    svg(
        r##"<path fill="#000" stroke="none" fill-rule="evenodd" d="M7 10 a7 7 0 1 0 14 0 a7 7 0 1 0 -14 0 Z M13.2 6.2 h2 v8 h-2 Z M11.4 8.2 L13.2 6.2 L13.2 8.6 Z"/><path fill="#000" stroke="none" d="M9.2 13.6 L3 21 L12.6 16.6 Z"/>"##,
    )
}
pub fn text() -> icon::Handle {
    svg(r##"<path d="M5 5 L19 5 M12 5 L12 20 M9 20 L15 20"/>"##)
}
pub fn emoji() -> icon::Handle {
    svg(
        r##"<circle cx="12" cy="12" r="9"/><path d="M8 14.5 Q12 18 16 14.5"/><circle cx="9" cy="9.5" r="0.6" fill="#000"/><circle cx="15" cy="9.5" r="0.6" fill="#000"/>"##,
    )
}
pub fn undo() -> icon::Handle {
    svg(r##"<path d="M9 14 L4 9 L9 4"/><path d="M4 9 L14 9 A6 6 0 0 1 14 21 L10 21"/>"##)
}
pub fn redo() -> icon::Handle {
    svg(r##"<path d="M15 14 L20 9 L15 4"/><path d="M20 9 L10 9 A6 6 0 0 0 10 21 L14 21"/>"##)
}
pub fn minus() -> icon::Handle {
    svg(r##"<path d="M6 12 L18 12"/>"##)
}
pub fn plus() -> icon::Handle {
    svg(r##"<path d="M6 12 L18 12 M12 6 L12 18"/>"##)
}
pub fn close() -> icon::Handle {
    svg(r##"<path d="M6 6 L18 18 M18 6 L6 18"/>"##)
}

/// Two overlapping sheets.
pub fn copy() -> icon::Handle {
    svg(
        r##"<rect x="8.5" y="8.5" width="11" height="12" rx="1.5"/><path d="M15.5 8.5 V5 a1.5 1.5 0 0 0 -1.5 -1.5 H6 a1.5 1.5 0 0 0 -1.5 1.5 V15 a1.5 1.5 0 0 0 1.5 1.5 H8.5"/>"##,
    )
}
/// Save (floppy disk); the action also copies.
pub fn copy_save() -> icon::Handle {
    svg(
        r##"<path d="M5 3.5 H16 L20.5 8 V19 a1.5 1.5 0 0 1 -1.5 1.5 H5 a1.5 1.5 0 0 1 -1.5 -1.5 V5 a1.5 1.5 0 0 1 1.5 -1.5 Z"/><path d="M7.5 3.5 V8.5 H14.5 V3.5"/><rect x="7" y="13" width="10" height="7.5"/>"##,
    )
}
