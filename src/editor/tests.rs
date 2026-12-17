//! The editor's state machine, driven by messages the way the overlay drives it.

use std::collections::BTreeMap;

use cosmic::iced::keyboard::key::{Code, Named, Physical};
use cosmic::iced::keyboard::{Key, Modifiers};

use super::*;

/// An editor over one 400 × 300 monitor at the desktop origin, with a region drawn.
fn editor() -> Editor {
    let image = OutputImage {
        name: "test".into(),
        width: 400,
        height: 300,
        rgba: vec![128; 400 * 300 * 4],
        pos: Some((0.0, 0.0)),
        scale: Some(1.0),
        pixel_pos: None,
    };
    let (keys, _) = Keymap::new(false, &BTreeMap::new());
    let flags = Flags { images: vec![image], outcome: Default::default(), keys };
    let mut ed = Editor::new(Core::default(), flags);
    drag(&mut ed, p(50.0, 50.0), p(350.0, 250.0));
    assert!(ed.region.is_some());
    ed
}

fn drag(ed: &mut Editor, from: P, to: P) {
    let _ = ed.update_msg(Msg::Press { q: from, right: false });
    let _ = ed.update_msg(Msg::Move { q: from.add(to).mul(0.5) });
    let _ = ed.update_msg(Msg::Move { q: to });
    let _ = ed.update_msg(Msg::Release);
}

fn click(ed: &mut Editor, at: P) {
    let _ = ed.update_msg(Msg::Press { q: at, right: false });
    let _ = ed.update_msg(Msg::Release);
}

fn key(ed: &mut Editor, key: Key, text: Option<&str>) {
    let mods = Modifiers::default();
    let _ = ed.update_msg(Msg::Key { key, physical: Physical::Code(Code::F24), mods, text: text.map(str::to_string) });
}

fn typed(ed: &Editor) -> &str {
    match &ed.objs[ed.editing.expect("editing")] {
        Obj::Text { text, .. } => text,
        _ => panic!("not text"),
    }
}

#[test]
fn drawing_an_arrow_adds_one_object_and_one_undo_step() {
    let mut ed = editor();
    drag(&mut ed, p(100.0, 100.0), p(200.0, 150.0));
    assert_eq!(ed.objs.len(), 1);
    assert_eq!(ed.undo.len(), 1);
    let _ = ed.update_msg(Msg::Undo);
    assert!(ed.objs.is_empty());
    let _ = ed.update_msg(Msg::Redo);
    assert_eq!(ed.objs.len(), 1);
}

#[test]
fn a_click_with_a_drawing_tool_leaves_nothing_behind() {
    let mut ed = editor();
    click(&mut ed, p(100.0, 100.0));
    assert!(ed.objs.is_empty());
    assert!(ed.undo.is_empty());
}

#[test]
fn dragging_an_object_moves_it_and_delete_removes_it() {
    let mut ed = editor();
    let _ = ed.update_msg(Msg::Tool(Tool::Rect));
    drag(&mut ed, p(100.0, 100.0), p(200.0, 200.0));
    // Grab the box's left edge and move it 20 right.
    drag(&mut ed, p(100.0, 150.0), p(120.0, 150.0));
    let Obj::Rect { center, .. } = &ed.objs[0] else { panic!() };
    assert!((center.x - 170.0).abs() < 0.01, "{center:?}");
    assert_eq!(ed.undo.len(), 2);
    let _ = ed.update_msg(Msg::Delete);
    assert!(ed.objs.is_empty());
}

#[test]
fn text_is_typed_at_the_caret_and_an_empty_box_disappears() {
    let mut ed = editor();
    let _ = ed.update_msg(Msg::Tool(Tool::Text));
    click(&mut ed, p(100.0, 100.0));
    for c in ["a", "c"] {
        key(&mut ed, Key::Character(c.into()), Some(c));
    }
    key(&mut ed, Key::Named(Named::ArrowLeft), None);
    key(&mut ed, Key::Character("b".into()), Some("b"));
    assert_eq!(typed(&ed), "abc");
    key(&mut ed, Key::Named(Named::End), None);
    key(&mut ed, Key::Named(Named::Backspace), None);
    assert_eq!(typed(&ed), "ab");
    // Backspace takes a whole emoji with its modifier, not half of it.
    key(&mut ed, Key::Character("👍🏽".into()), Some("👍🏽"));
    key(&mut ed, Key::Named(Named::Backspace), None);
    assert_eq!(typed(&ed), "ab");
    let _ = ed.update_msg(Msg::Tool(Tool::Arrow));
    assert_eq!(ed.objs.len(), 1);

    // A box left empty is dropped, with no undo step.
    let undo = ed.undo.len();
    let _ = ed.update_msg(Msg::Tool(Tool::Text));
    click(&mut ed, p(250.0, 200.0));
    key(&mut ed, Key::Named(Named::Escape), None);
    assert_eq!(ed.objs.len(), 1);
    assert_eq!(ed.undo.len(), undo);
}

#[test]
fn right_click_on_empty_space_returns_to_the_previous_tool() {
    let mut ed = editor();
    let _ = ed.update_msg(Msg::Tool(Tool::Rect));
    let _ = ed.update_msg(Msg::Press { q: p(200.0, 200.0), right: true });
    assert_eq!(ed.tool, Tool::Arrow);
}

#[test]
fn escape_deselects_before_it_cancels() {
    let mut ed = editor();
    drag(&mut ed, p(100.0, 100.0), p(200.0, 150.0));
    assert!(ed.selected.is_some());
    key(&mut ed, Key::Named(Named::Escape), None);
    assert!(ed.selected.is_none());
    assert!(!ed.finished);
}

#[test]
fn copy_hands_back_the_region_at_its_size() {
    let mut ed = editor();
    let _ = ed.update_msg(Msg::Copy);
    let out = ed.outcome.lock().unwrap().take().expect("an image");
    assert_eq!((out.image.width, out.image.height, out.save, out.scale), (300, 200, false, 1.0));
}

#[test]
fn a_2x_monitor_exports_at_native_pixels() {
    let mut ed = editor();
    ed.screens[0].scale = 2.0; // 400 × 300 px = 200 × 150 logical
    ed.region = Some(Region { x: 10.0, y: 10.0, w: 100.0, h: 50.0 });
    let _ = ed.update_msg(Msg::Done);
    let out = ed.outcome.lock().unwrap().take().expect("an image");
    assert_eq!((out.image.width, out.image.height, out.save, out.scale), (200, 100, true, 2.0));
}

#[test]
fn dragging_out_a_region_skips_the_composite_until_release() {
    let mut ed = editor();
    let _ = ed.update_msg(Msg::Press { q: p(20.0, 20.0), right: false });
    let _ = ed.update_msg(Msg::Move { q: p(300.0, 200.0) });
    assert!(matches!(ed.drag, Drag::NewRegion { .. }));
    assert!(ed.live_region());
    assert!(ed.view.is_none(), "no composite while the region is being dragged");
    let _ = ed.update_msg(Msg::Release);
    assert!(!ed.live_region());
    assert!(ed.view.is_some(), "the composite is built on release");
}

#[test]
fn resizing_a_region_with_annotations_keeps_the_composite() {
    let mut ed = editor();
    drag(&mut ed, p(100.0, 100.0), p(200.0, 150.0));
    let _ = ed.update_msg(Msg::Press { q: p(350.0, 250.0), right: false });
    let _ = ed.update_msg(Msg::Move { q: p(370.0, 270.0) });
    assert!(matches!(ed.drag, Drag::RegionResize { .. }));
    assert!(!ed.live_region());
    assert!(ed.view.is_some());
}
