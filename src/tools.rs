//! The drawing tools. Each tool is described once, in `TOOLS`: its toolbar label and
//! icon, its name in the config and state files, and its default key. Adding a tool
//! means a variant here, a row in `TOOLS`, and what it draws in `editor::input`.

use cosmic::iced::keyboard::key::Code;
use cosmic::widget::icon;

use crate::icons;
use crate::model::Obj;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Select,
    Arrow,
    Line,
    Rect,
    XBox,
    Step,
    Text,
    Emoji,
}

pub struct ToolSpec {
    pub tool: Tool,
    /// Shown in the toolbar tooltip.
    pub label: &'static str,
    /// Used in config.toml `[keys]` and the state file.
    pub name: &'static str,
    /// Default key, by position, on the left half of the keyboard.
    pub key: Code,
    pub icon: fn() -> icon::Handle,
}

pub const TOOLS: [ToolSpec; 8] = [
    ToolSpec { tool: Tool::Select, label: "Select", name: "select", key: Code::KeyV, icon: icons::select },
    ToolSpec { tool: Tool::Arrow, label: "Arrow", name: "arrow", key: Code::KeyA, icon: icons::arrow },
    ToolSpec { tool: Tool::Line, label: "Line", name: "line", key: Code::KeyS, icon: icons::line },
    ToolSpec { tool: Tool::Rect, label: "Box", name: "box", key: Code::KeyB, icon: icons::rect },
    ToolSpec { tool: Tool::XBox, label: "X-box", name: "xbox", key: Code::KeyX, icon: icons::xbox },
    ToolSpec { tool: Tool::Step, label: "Step incrementor", name: "step", key: Code::KeyC, icon: icons::step },
    ToolSpec { tool: Tool::Text, label: "Text", name: "text", key: Code::KeyT, icon: icons::text },
    ToolSpec { tool: Tool::Emoji, label: "Emoji", name: "emoji", key: Code::KeyE, icon: icons::emoji },
];

/// Small / medium / large presets per kind of object.
pub const STROKE: [f32; 3] = [3.0, 5.0, 8.0];
pub const STEP_R: [f32; 3] = [13.0, 17.0, 23.0];
pub const TEXT_PX: [f32; 3] = [16.0, 22.0, 32.0];
pub const EMOJI_PX: [f32; 3] = [36.0, 56.0, 84.0];

impl Tool {
    /// Position in `TOOLS` (and in per-tool arrays indexed like it).
    pub fn index(self) -> usize {
        TOOLS.iter().position(|s| s.tool == self).expect("every tool is in TOOLS")
    }

    pub fn spec(self) -> &'static ToolSpec {
        &TOOLS[self.index()]
    }

    /// The tool that draws this kind of object, so its colour and size go to that tool.
    pub fn of(o: &Obj) -> Tool {
        match o {
            Obj::Arrow { head: true, .. } => Tool::Arrow,
            Obj::Arrow { .. } => Tool::Line,
            Obj::Rect { cross: true, .. } => Tool::XBox,
            Obj::Rect { .. } => Tool::Rect,
            Obj::Step { .. } => Tool::Step,
            Obj::Text { .. } => Tool::Text,
            Obj::Emoji { .. } => Tool::Emoji,
        }
    }
}

/// Which S/M/L preset the object is at, or None if it was resized freely.
pub fn size_index(o: &Obj) -> Option<usize> {
    let (v, presets) = match o {
        Obj::Arrow { width, .. } | Obj::Rect { width, .. } => (*width, &STROKE),
        Obj::Step { r, .. } => (*r, &STEP_R),
        Obj::Text { size, .. } => (*size, &TEXT_PX),
        Obj::Emoji { size, .. } => (*size, &EMOJI_PX),
    };
    presets.iter().position(|x| (x - v).abs() < 0.01)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PALETTE, p};

    #[test]
    fn table_is_in_enum_order() {
        for (i, s) in TOOLS.iter().enumerate() {
            assert_eq!(s.tool.index(), i);
        }
    }

    #[test]
    fn freely_resized_text_has_no_preset_until_snapped() {
        let mut t = Obj::Text {
            center: p(0.0, 0.0),
            text: "hi".into(),
            size: TEXT_PX[1],
            rot: 0.0,
            color: PALETTE[0],
            measured: (0.0, 0.0),
            tid: 0,
        };
        assert_eq!(size_index(&t), Some(1));
        if let Obj::Text { size, .. } = &mut t {
            *size = 27.0;
        }
        assert_eq!(size_index(&t), None);
        assert_eq!(Tool::of(&t), Tool::Text);
    }

    #[test]
    fn objects_map_to_the_tool_that_draws_them() {
        let line = Obj::Arrow { pts: vec![], color: PALETTE[0], width: STROKE[0], head: false, from: None };
        let xbox = Obj::Rect {
            center: p(0.0, 0.0),
            size: (1.0, 1.0),
            rot: 0.0,
            color: PALETTE[0],
            width: STROKE[2],
            cross: true,
        };
        assert_eq!(Tool::of(&line), Tool::Line);
        assert_eq!(Tool::of(&xbox), Tool::XBox);
        assert_eq!(size_index(&xbox), Some(2));
    }
}
