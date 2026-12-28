//! The menus, described once: a real menu bar on macOS, one inside the window elsewhere.

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    New,
    Open,
    Place,
    Save,
    SaveAs,
    Export,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Deselect,
    Resize,
    Crop,
    NewLayer,
    Duplicate,
    FlipX,
    FlipY,
    TurnRight,
    TurnLeft,
    Grid,
    Snap,
    Layers,
    Fit,
    Actual,
    English,
    Thai,
    Help,
    CheckUpdate,
    AutoUpdate,
    Quit,
}
use Action::*;

const fn cmd(key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::COMMAND, key))
}
const fn shift(key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key))
}

/// English and Thai.
pub type Text = (&'static str, &'static str);

/// None is a separator.
pub type Item = Option<(Action, Text, Option<KeyboardShortcut>)>;

pub const MENUS: [(Text, &[Item]); 6] = [
    (
        ("File", "ไฟล์"),
        &[
            Some((New, ("New…", "ภาพใหม่…"), cmd(Key::N))),
            Some((Open, ("Open…", "เปิด…"), cmd(Key::O))),
            Some((Place, ("Place Picture as Layer…", "วางรูปเป็นเลเยอร์…"), shift(Key::O))),
            None,
            Some((Save, ("Save Project (.ora)", "บันทึกโปรเจกต์ (.ora)"), cmd(Key::S))),
            Some((SaveAs, ("Save As…", "บันทึกเป็น…"), shift(Key::S))),
            Some((Export, ("Export Picture (PNG, JPG…)", "ส่งออกเป็นรูป (PNG, JPG…)"), cmd(Key::E))),
        ],
    ),
    (
        ("Edit", "แก้ไข"),
        &[
            Some((Undo, ("Undo", "เลิกทำ"), cmd(Key::Z))),
            Some((Redo, ("Redo", "ทำซ้ำ"), shift(Key::Z))),
            None,
            Some((Cut, ("Cut", "ตัด"), cmd(Key::X))),
            Some((Copy, ("Copy", "คัดลอก"), cmd(Key::C))),
            Some((Paste, ("Paste", "วาง"), cmd(Key::V))),
            None,
            Some((SelectAll, ("Select All", "เลือกทั้งหมด"), cmd(Key::A))),
            Some((Deselect, ("Deselect", "ยกเลิกการเลือก"), cmd(Key::D))),
        ],
    ),
    (
        ("View", "มุมมอง"),
        &[
            Some((Grid, ("Show Grid", "แสดง Grid"), cmd(Key::G))),
            Some((Snap, ("Snap", "Snap"), None)),
            Some((Layers, ("Show Layers Panel", "แสดงแผงเลเยอร์"), None)),
            None,
            Some((Fit, ("Fit to Window", "พอดีหน้าต่าง"), cmd(Key::Num0))),
            Some((Actual, ("Actual Size (100%)", "ขนาดจริง (100%)"), cmd(Key::Num1))),
            None,
            Some((English, ("English", "English"), None)),
            Some((Thai, ("ไทย", "ไทย"), None)),
        ],
    ),
    (("Image", "ภาพ"), &[Some((Resize, ("Resize Image…", "ปรับขนาดภาพ…"), None)), Some((Crop, ("Crop to Selection", "ครอบตัดตามพื้นที่ที่เลือก"), None))]),
    (
        ("Layer", "เลเยอร์"),
        &[
            Some((NewLayer, ("New Layer", "เลเยอร์ใหม่"), shift(Key::N))),
            Some((Duplicate, ("Duplicate", "ทำสำเนา"), cmd(Key::J))),
            None,
            Some((FlipX, ("Flip Horizontally", "พลิกซ้าย-ขวา"), None)),
            Some((FlipY, ("Flip Vertically", "พลิกบน-ล่าง"), None)),
            Some((TurnRight, ("Rotate Right 90°", "หมุนขวา 90°"), None)),
            Some((TurnLeft, ("Rotate Left 90°", "หมุนซ้าย 90°"), None)),
        ],
    ),
    (
        ("Help", "วิธีใช้"),
        &[
            Some((Help, ("Tools and Shortcuts", "เครื่องมือและปุ่มลัด"), None)),
            None,
            Some((CheckUpdate, ("Check for Updates…", "ตรวจหาอัปเดต…"), None)),
            Some((AutoUpdate, ("Update Automatically", "อัปเดตอัตโนมัติ"), None)),
        ],
    ),
];

pub fn items() -> impl Iterator<Item = (Action, Text, Option<KeyboardShortcut>)> {
    MENUS.iter().flat_map(|(_, items)| items.iter().flatten().copied())
}

#[cfg(target_os = "macos")]
pub mod native {
    use super::*;
    use crate::lang::{thai, tr};
    use eframe::egui::Context;
    use muda::accelerator::Accelerator;
    use muda::{AboutMetadata, CheckMenuItem, Menu, MenuEvent, PredefinedMenuItem as Stock, Submenu};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};

    pub struct MenuBar {
        /// Dropping this would take the menus off the screen.
        _menu: Menu,
        items: Vec<(Action, CheckMenuItem, (bool, bool))>,
        clicks: Receiver<MenuEvent>,
        /// The language the menus were made in.
        pub thai: bool,
    }

    impl MenuBar {
        /// Must run on the main thread once the app has started.
        pub fn new(ctx: Context) -> muda::Result<Self> {
            let item = |action: Action, label: &str, keys: Option<KeyboardShortcut>| {
                let keys = keys.and_then(|k| {
                    let shift = if k.modifiers.shift { "Shift+" } else { "" };
                    format!("Cmd+{shift}{}", k.logical_key.name()).parse::<Accelerator>().ok()
                });
                CheckMenuItem::with_id(format!("{action:?}"), label, true, false, keys)
            };
            let menu = Menu::new();
            let mut items = vec![];

            // The stock Quit ends the app at once, unsaved work included, so this one asks first.
            let quit = item(Quit, tr("Quit RSPaint", "ออกจาก RSPaint"), cmd(Key::Q));
            let about = AboutMetadata {
                name: Some("RSPaint".into()),
                version: Some(env!("CARGO_PKG_VERSION").into()),
                ..Default::default()
            };
            let app = Submenu::new("RSPaint", true);
            app.append_items(&[
                &Stock::about(Some(tr("About RSPaint", "เกี่ยวกับ RSPaint")), Some(about)),
                &Stock::separator(),
                &Stock::services(Some(tr("Services", "บริการ"))),
                &Stock::separator(),
                &Stock::hide(Some(tr("Hide RSPaint", "ซ่อน RSPaint"))),
                &Stock::hide_others(Some(tr("Hide Others", "ซ่อนแอปอื่น"))),
                &Stock::show_all(Some(tr("Show All", "แสดงทั้งหมด"))),
                &Stock::separator(),
                &quit,
            ])?;
            menu.append(&app)?;
            items.push((Quit, quit, (true, false)));

            let window = Submenu::new(tr("Window", "หน้าต่าง"), true);
            window.append_items(&[
                &Stock::minimize(Some(tr("Minimize", "ย่อเก็บ"))),
                &Stock::maximize(Some(tr("Zoom", "ซูม"))),
                &Stock::fullscreen(Some(tr("Enter Full Screen", "เต็มหน้าจอ"))),
                &Stock::separator(),
                &Stock::bring_all_to_front(Some(tr("Bring All to Front", "นำทั้งหมดมาไว้ด้านหน้า"))),
            ])?;
            let mut last = None;
            for (i, (title, entries)) in MENUS.iter().enumerate() {
                let sub = Submenu::new(tr(title.0, title.1), true);
                for entry in *entries {
                    if let Some((action, label, keys)) = *entry {
                        let it = item(action, tr(label.0, label.1), keys);
                        sub.append(&it)?;
                        items.push((action, it, (true, false)));
                    } else {
                        sub.append(&Stock::separator())?;
                    }
                }
                // Help comes last on a Mac, right after Window.
                if i + 1 == MENUS.len() {
                    menu.append(&window)?;
                    last = Some(sub.clone());
                }
                menu.append(&sub)?;
            }
            menu.init_for_nsapp();
            window.set_as_windows_menu_for_nsapp();
            if let Some(help) = last {
                help.set_as_help_menu_for_nsapp();
            }

            let (send, clicks) = channel();
            MenuEvent::set_event_handler(Some(Arc::new(move |e| {
                let _ = send.send(e);
                ctx.request_repaint();
            })));
            Ok(Self { _menu: menu, items, clicks, thai: thai() })
        }

        pub fn clicked(&self) -> Vec<Action> {
            let find = |e: MenuEvent| self.items.iter().find(|i| *i.1.id() == e.id).map(|i| i.0);
            self.clicks.try_iter().filter_map(find).collect()
        }

        /// Greys out and ticks items; `state` gives (enabled, ticked).
        pub fn refresh(&mut self, state: impl Fn(Action) -> (bool, bool)) {
            for (action, item, shown) in &mut self.items {
                let now = state(*action);
                if now.0 != shown.0 {
                    item.set_enabled(now.0);
                }
                // Clicking flips the tick by itself, so compare with what is really there.
                if item.is_checked() != now.1 {
                    item.set_checked(now.1);
                }
                *shown = now;
            }
        }
    }
}
