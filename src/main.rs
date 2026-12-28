#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod doc;
mod heal;
mod lang;
mod menu;
mod text;
mod update;

use doc::{Doc, Ink, Layer, MAX_SIDE, Stroke, WHITE, fit, flatten, flood, load_image, save_image, size_of};
use eframe::egui::{
    self, Button, Color32, ColorImage, CursorIcon, Event, Key, Modifiers, PointerButton,
    Pos2, Rect, Sense, Shape, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icons;
use lang::tr;
use menu::Action;
use image::{Rgba, RgbaImage, imageops};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use text::TextEngine;
use update::{News, State, Updates};

/// How near, in screen points, an object must come before it snaps.
const REACH: f32 = 8.0;
const UNDO_BYTES: usize = 512 << 20;
const ACCENT: Color32 = Color32::from_rgb(0, 120, 215);
const GUIDE: Color32 = Color32::from_rgb(255, 0, 140);
const UV: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
const OPEN_TYPES: [&str; 7] = ["ora", "png", "jpg", "jpeg", "bmp", "gif", "webp"];

const PALETTE: [u32; 20] = [
    0x000000, 0x7F7F7F, 0x880015, 0xED1C24, 0xFF7F27, 0xFFF200, 0x22B14C, 0x00A2E8, 0x3F48CC, 0xA349A4,
    0xFFFFFF, 0xC3C3C3, 0xB97A57, 0xFFAEC9, 0xFFC90E, 0xEFE4B0, 0xB5E61D, 0x99D9EA, 0x7092BE, 0xC8BFE7,
];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Move,
    Select,
    Brush,
    Eraser,
    Fill,
    Pick,
    Line,
    Rect,
    Ellipse,
    Text,
}

/// What Delete does to the selected part.
#[derive(Clone, Copy, PartialEq)]
enum Erase {
    Clear,
    Soft,
    Blend,
    BlendText,
    Pixelate,
    PixelateText,
}

const ERASES: [(Erase, menu::Text, menu::Text); 6] = [
    (Erase::Clear, ("Transparent", "โปร่งใส"), ("Leaves a hole with sharp edges", "ลบเป็นช่องโปร่งใส ขอบคม")),
    (Erase::Soft, ("Soft edge", "ขอบฟุ้ง"), ("Leaves a hole whose edges fade out", "ลบเป็นช่องโปร่งใส ขอบค่อย ๆ จาง")),
    (Erase::Blend, ("Blend in", "เนียนกับพื้นหลัง"), ("Fills the hole with what is around it. Select a little more than what should go", "เติมด้วยสีและลายจากบริเวณรอบ ๆ เลือกให้เกินสิ่งที่จะลบเล็กน้อย")),
    (Erase::BlendText, ("Blend in text", "เนียนแค่ข้อความ"), ("Removes only the text and keeps the background", "ลบเฉพาะตัวหนังสือ พื้นหลังอยู่เหมือนเดิม")),
    (Erase::Pixelate, ("Pixelate", "เบลอเป็นเม็ด"), ("Hides what is there behind blocks. For passwords and the like use Blend in or Transparent", "บังด้วยเม็ดสี ถ้าเป็นรหัสผ่านหรือข้อมูลลับ ให้ใช้เนียนกับพื้นหลังหรือโปร่งใสแทน")),
    (Erase::PixelateText, ("Pixelate text", "เบลอแค่ข้อความ"), ("Hides only the text behind blocks. For passwords and the like use Blend in or Transparent", "บังเฉพาะตัวหนังสือด้วยเม็ดสี ถ้าเป็นรหัสผ่านหรือข้อมูลลับ ให้ใช้เนียนกับพื้นหลังหรือโปร่งใสแทน")),
];

const TOOLS: [(Tool, Key, &str, menu::Text, menu::Text); 10] = [
    (Tool::Select, Key::M, icons::SELECTION, ("Select", "เลือกพื้นที่"), ("Click a picture to select its layer. Click again for the one below it\nDrag a box, then drag inside it to lift that part onto a new layer\nBackspace deletes it the way picked beside this button\nPick another way afterwards and the result follows", "คลิกรูปบนภาพเพื่อเลือกเลเยอร์ของรูปนั้น คลิกซ้ำเพื่อเลือกตัวที่อยู่ข้างใต้\nลากกรอบ แล้วลากข้างในเพื่อแยกออกเป็นเลเยอร์ใหม่\nBackspace ลบส่วนนั้นตามโหมดที่เลือกไว้ข้างปุ่มนี้\nลบแล้วเปลี่ยนโหมดหรือค่า px ได้ ผลจะเปลี่ยนตามทันที")),
    (
        Tool::Move,
        Key::V,
        icons::ARROWS_OUT_CARDINAL,
        ("Move / Resize", "ย้าย / ย่อขยาย"),
        ("Click a picture and drag it. Drag a corner to resize (Shift = free proportions)\nArrow keys move by one pixel and speed up while held\nBackspace deletes the picture", "คลิกรูปบนภาพแล้วลากได้เลย ลากมุมเพื่อย่อขยาย (Shift = ไม่ล็อกสัดส่วน)\nปุ่มลูกศรขยับทีละพิกเซล กดค้างแล้วจะเร็วขึ้นเรื่อย ๆ\nBackspace ลบรูปที่เลือก"),
    ),
    (Tool::Brush, Key::B, icons::PAINT_BRUSH, ("Brush", "แปรง"), ("Right button draws with the second color", "คลิกขวาวาดด้วยสีที่สอง")),
    (Tool::Fill, Key::F, icons::PAINT_BUCKET, ("Fill", "ถังสี"), ("Fills the area you see, on the selected layer", "เทสีตามพื้นที่ที่มองเห็น ลงบนเลเยอร์ที่เลือก")),
    (Tool::Text, Key::T, icons::TEXT_T, ("Text", "ข้อความ"), ("Click where to type", "คลิกตำแหน่งที่จะพิมพ์")),
    (Tool::Eraser, Key::E, icons::ERASER, ("Eraser", "ยางลบ"), ("Erases the selected layer only", "ลบเฉพาะเลเยอร์ที่เลือก")),
    (Tool::Pick, Key::I, icons::EYEDROPPER, ("Pick color", "ดูดสี"), ("Right click picks the second color", "คลิกขวาเก็บเป็นสีที่สอง")),
    (Tool::Line, Key::L, icons::LINE_SEGMENT, ("Line", "เส้นตรง"), ("Shift = 45° steps", "Shift = ทีละ 45°")),
    (Tool::Rect, Key::R, icons::RECTANGLE, ("Rectangle", "สี่เหลี่ยม"), ("Shift = square", "Shift = จัตุรัส")),
    (Tool::Ellipse, Key::O, icons::CIRCLE, ("Ellipse", "วงรี"), ("Shift = circle", "Shift = วงกลม")),
];

/// Ribbon button sizes: one fills the ribbon's height, two of the others stack.
const BIG: f32 = 58.0;
const SMALL: f32 = 28.0;

enum Drag {
    Paint { stroke: Stroke, from: Pos2, area: Rect, ink: Ink },
    Move { grab: Pos2, from: Pos2, ink: Rect, lifted: bool },
    Resize { anchor: Pos2, corner: Pos2, ink: Rect, to: Rect },
    /// `click`: where it began, if letting go there picks the layer instead.
    Select { from: Pos2, click: Option<Pos2> },
    /// Moving the edges of the canvas; `way` says which, as in `App::canvas_knobs`.
    Canvas { way: Vec2, to: Rect },
}

struct Typing {
    before: Doc,
    at: Pos2,
    text: String,
    focused: bool,
    /// What the layer currently shows, so it is redrawn only when something changes.
    shown: Option<(String, String, f32, [u8; 4])>,
}

/// Arrow keys being held to move a layer.
struct Nudge {
    before: Doc,
    held: f32,
    /// Fraction of a pixel not moved yet.
    rest: Vec2,
}

/// Pixels per second after holding an arrow key for `t` seconds: slow enough to place, then fast.
fn nudge_speed(t: f32) -> f32 {
    (20.0 + 250.0 * t * t).min(1500.0)
}

/// Common sizes to start a new image with, by what they are for.
const SIZES: [(menu::Text, &[(menu::Text, [u32; 2])]); 3] = [
    (
        ("Screen", "หน้าจอ"),
        &[
            (("HD", "HD"), [1280, 720]),
            (("Full HD", "Full HD"), [1920, 1080]),
            (("4K", "4K"), [3840, 2160]),
            (("Icon", "ไอคอน"), [512, 512]),
        ],
    ),
    (
        ("Social media", "โซเชียลมีเดีย"),
        &[
            (("Square post", "โพสต์จัตุรัส"), [1080, 1080]),
            (("Portrait post", "โพสต์แนวตั้ง"), [1080, 1350]),
            (("Story", "สตอรี่"), [1080, 1920]),
        ],
    ),
    (
        ("Print, 300 dpi", "งานพิมพ์ 300 dpi"),
        &[
            (("A4", "A4"), [2480, 3508]),
            (("A5", "A5"), [1748, 2480]),
            (("Photo 4×6 in", "รูปถ่าย 4×6 นิ้ว"), [1200, 1800]),
        ],
    ),
];

/// Size of the picture on the clipboard, shrunk like pasting does if it is too large.
fn clip_size() -> Option<[u32; 2]> {
    let img = arboard::Clipboard::new().and_then(|mut c| c.get_image()).ok()?;
    let size = vec2(img.width as f32, img.height as f32);
    let size = size * (MAX_SIDE as f32 / size.max_elem()).min(1.0);
    Some([size.x, size.y].map(|v| v.round().max(1.0) as u32))
}

struct SizeDialog {
    w: u32,
    h: u32,
    /// Size of the picture on the clipboard.
    clip: Option<[u32; 2]>,
    new: bool,
    scale: bool,
}

impl SizeDialog {
    /// The sizes to pick from. True if one was double-clicked, which also creates the image.
    fn sizes(&mut self, ui: &mut Ui) -> bool {
        let soft = ui.visuals().text_color().gamma_multiply(0.85);
        let mut done = false;
        let mut choice = |ui: &mut Ui, name: &str, [w, h]: [u32; 2]| {
            // Turned sideways it is still the same size.
            let on = [w, h] == [self.w, self.h] || [h, w] == [self.w, self.h];
            let color = if on { ui.visuals().selection.stroke.color } else { soft };
            let size = egui::RichText::new(format!("{w} × {h}")).color(color);
            let r = ui.add(Button::selectable(on, name).right_text(size).min_size(vec2(ui.available_width(), 26.0)));
            if r.clicked() {
                [self.w, self.h] = [w, h];
            }
            done |= r.double_clicked();
        };
        let title = |ui: &mut Ui, text: &str| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(text).size(11.0).color(soft));
        };
        if let Some(size) = self.clip {
            choice(ui, tr("Picture on the clipboard", "รูปในคลิปบอร์ด"), size);
        } else {
            ui.label(egui::RichText::new(tr("Copy a picture to use its size here", "คัดลอกรูปไว้ เพื่อใช้ขนาดของรูปนั้นที่นี่")).color(soft));
        }
        for (name, sizes) in SIZES {
            title(ui, tr(name.0, name.1));
            for (name, size) in sizes { choice(ui, tr(name.0, name.1), *size) }
        }
        done
    }

    /// A sheet in the shape of the new image.
    fn preview(&self, ui: &mut Ui) {
        let (space, _) = ui.allocate_exact_size(vec2(200.0, 256.0), Sense::hover());
        ui.painter().rect_filled(space, 4.0, Color32::from_gray(if ui.visuals().dark_mode { 40 } else { 190 }));
        let size = vec2(self.w as f32, self.h as f32);
        let size = (size * ((space.size() - Vec2::splat(32.0)) / size).min_elem()).max(Vec2::splat(1.0));
        let sheet = Rect::from_center_size(space.center(), size);
        ui.painter().rect_filled(sheet, 0.0, Color32::WHITE);
        ui.painter().rect_stroke(sheet, 0.0, (1.0, Color32::from_gray(110)), StrokeKind::Outside);
    }
}

struct Filling {
    erase: Erase,
    result: mpsc::Receiver<(Layer, bool)>,
    stop: Arc<AtomicBool>,
}

/// A deletion that takes longer than this shows that it is being worked on.
const QUICK: Duration = Duration::from_millis(if cfg!(test) { 60_000 } else { 150 });

struct App {
    doc: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    unsaved: bool,
    /// Project file that Save writes to.
    path: Option<PathBuf>,
    /// Widget whose ongoing edit already has its undo step.
    editing: Option<egui::Id>,

    tool: Tool,
    colors: [[u8; 4]; 2],
    size: f32,
    hardness: f32,
    opacity: f32,
    filled: bool,
    tolerance: u8,
    mirror: bool,
    family: String,
    font_size: f32,
    grid_on: bool,
    grid: f32,
    snap: bool,

    sel: Option<Rect>,
    erase: Erase,
    /// Width of a soft edge.
    feather: f32,
    /// Size of the blocks when pixelating.
    block: f32,
    /// The last deletion, while it can still follow the settings: where, on which layer,
    /// and whether it changed anything.
    erased: Option<(Rect, u64, bool)>,
    /// A deletion that is still being worked out. Nothing else can be done meanwhile.
    filling: Option<Filling>,
    /// The gesture in progress and the document as it was before it.
    drag: Option<(Drag, Doc)>,
    lines: [Vec<f32>; 2],
    guides: [Option<f32>; 2],
    typing: Option<Typing>,
    nudge: Option<Nudge>,
    show_layers: bool,
    show_help: bool,
    /// The language came from the menu, not from the system, so remember it.
    lang_picked: bool,
    /// Blank alert tied to our window, so that alerts slide out of it as sheets on a Mac.
    alert: rfd::MessageDialog,
    /// Menu picks waiting for the next frame.
    asked: Vec<Action>,
    #[cfg(target_os = "macos")]
    menu: Option<menu::native::MenuBar>,
    dialog: Option<SizeDialog>,
    updates: Updates,
    hint: String,

    view: Rect,
    origin: Pos2,
    zoom: f32,
    fit_view: bool,

    dropped: Vec<PathBuf>,
    dropped_at: f64,
    v_down: bool,
    text: TextEngine,
    tex: HashMap<u64, (u64, TextureHandle)>,
    /// Layer, the revision its texture is at, and the part painted since.
    painted: Option<(u64, u64, Rect)>,
    /// Active layer's bounds, cached by revision and position.
    ink: Option<(u64, Pos2, Option<Rect>)>,
    checker: Option<TextureHandle>,
}

/// `layer` on a white background of its size. What is erased from it shows white, and
/// erasing or removing the background makes the picture transparent.
fn on_white(layer: Layer) -> Doc {
    let mut doc = Doc::new(RgbaImage::from_pixel(layer.img.width(), layer.img.height(), WHITE));
    doc.add(layer);
    doc
}

fn paper(w: u32, h: u32) -> Doc {
    on_white(Layer::new(format!("{} 1", tr("Layer", "เลเยอร์")), RgbaImage::new(w, h), Pos2::ZERO))
}

fn is_ora(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ora"))
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or(tr("Picture", "รูปภาพ").into(), |s| s.to_string_lossy().into_owned())
}

fn signs(v: Vec2) -> Vec2 {
    vec2(v.x.signum(), v.y.signum())
}

/// An icon-only button; `name` is what screen readers say and the tooltip shows.
fn icon(ui: &mut Ui, on: bool, glyph: &str, side: f32, name: &str, tip: &str) -> egui::Response {
    let text = egui::RichText::new(glyph).size(if side > 40.0 { 30.0 } else { 18.0 });
    let r = ui.add_sized([if side > 40.0 { 46.0 } else { side }, side], Button::selectable(on, text));
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), on, name));
    r.on_hover_text(if tip.is_empty() { name.into() } else { format!("{name}\n{tip}") })
}

/// A titled section of the ribbon.
fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        let title = ui.painter().layout_no_wrap(title.into(), egui::FontId::proportional(11.0), ui.visuals().weak_text_color());
        ui.set_min_width(title.size().x);
        let content = ui.horizontal(|ui| {
            ui.set_height(BIG);
            add(ui);
        });
        let (line, _) = ui.allocate_exact_size(vec2(content.response.rect.width().max(title.size().x), 14.0), Sense::hover());
        ui.painter().galley(line.center() - title.size() / 2.0, title, Color32::PLACEHOLDER);
    });
    ui.add(egui::Separator::default().spacing(2.0));
}

fn welcome() -> String {
    tr("Drop picture files onto the canvas", "ลากไฟล์รูปมาวางบนภาพได้เลย").into()
}

fn complain(alert: &rfd::MessageDialog, what: &str, e: impl std::fmt::Display) {
    alert
        .clone()
        .set_level(rfd::MessageLevel::Error)
        .set_title(what)
        .set_description(e.to_string())
        .show();
}

impl App {
    fn new() -> Self {
        let text = TextEngine::new();
        let family = text.thai_family().or(text.families.first().map(|f| f.as_str())).unwrap_or("").to_owned();
        Self {
            doc: paper(1280, 720),
            undo: vec![],
            redo: vec![],
            unsaved: false,
            path: None,
            editing: None,
            tool: Tool::Brush,
            colors: [[0, 0, 0, 255], [255; 4]],
            size: 6.0,
            hardness: 1.0,
            opacity: 1.0,
            filled: false,
            tolerance: 48,
            mirror: false,
            family,
            font_size: 48.0,
            grid_on: false,
            grid: 32.0,
            snap: true,
            sel: None,
            erase: Erase::Clear,
            feather: 20.0,
            block: 10.0,
            erased: None,
            filling: None,
            drag: None,
            lines: [vec![], vec![]],
            guides: [None; 2],
            typing: None,
            nudge: None,
            show_layers: true,
            show_help: false,
            lang_picked: false,
            alert: rfd::MessageDialog::new(),
            asked: vec![],
            #[cfg(target_os = "macos")]
            menu: None,
            dialog: None,
            updates: Updates::new(egui::Context::default()),
            hint: welcome(),
            view: Rect::ZERO,
            origin: Pos2::ZERO,
            zoom: 1.0,
            fit_view: true,
            dropped: vec![],
            dropped_at: 0.0,
            v_down: false,
            text,
            tex: HashMap::new(),
            painted: None,
            ink: None,
            checker: None,
        }
    }

    // ---- Undo ----

    fn commit(&mut self, before: Doc) {
        self.erased = None;
        self.undo.push(before);
        self.redo.clear();
        self.unsaved = true;
        // shortcut: assumes each step copies one canvas-sized layer; count real bytes if memory gets tight.
        let max = (UNDO_BYTES / (self.doc.w as usize * self.doc.h as usize * 4)).clamp(5, 200);
        if self.undo.len() > max {
            self.undo.remove(0);
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut Doc)) {
        let before = self.doc.clone();
        f(&mut self.doc);
        self.commit(before);
    }

    /// One undo step for a whole slider drag or typing session.
    fn commit_live(&mut self, r: &egui::Response, before: &Doc) {
        if r.changed() && self.editing != Some(r.id) {
            self.commit(before.clone());
            self.editing = Some(r.id);
        }
        if r.drag_stopped() || r.lost_focus() {
            self.editing = None;
        }
    }

    fn step(&mut self, back: bool) {
        self.finish_text();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(doc) = from.pop() {
            to.push(std::mem::replace(&mut self.doc, doc));
            self.sel = None;
            self.erased = None;
            self.unsaved = true;
        }
    }

    // ---- Files ----

    fn replace_doc(&mut self, doc: Doc, path: Option<PathBuf>) {
        self.doc = doc;
        self.path = path;
        self.undo.clear();
        self.redo.clear();
        self.unsaved = false;
        self.sel = None;
        self.erased = None;
        self.fit_view = true;
    }

    /// True when it is fine to throw the current picture away.
    fn may_discard(&mut self) -> bool {
        self.finish_text();
        if !self.unsaved {
            return true;
        }
        let (save, drop) = (tr("Save", "บันทึก"), tr("Don't Save", "ไม่บันทึก"));
        let answer = self
            .alert
            .clone()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(tr("Unsaved changes", "ยังไม่ได้บันทึก"))
            .set_description(tr("Save this project first? If you don't, your changes will be lost.", "บันทึกโปรเจกต์นี้ก่อนไหม? ถ้าไม่บันทึก งานที่แก้ไว้จะหายไป"))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(save.into(), drop.into(), tr("Cancel", "ยกเลิก").into()))
            .show();
        match answer {
            rfd::MessageDialogResult::Custom(s) if s == save => self.save(false),
            rfd::MessageDialogResult::Custom(s) => s == drop,
            rfd::MessageDialogResult::Yes => self.save(false),
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn open(&mut self, path: PathBuf) {
        let doc = if is_ora(&path) {
            std::fs::read(&path).map_err(Into::into).and_then(|data| Doc::from_ora(&data)).map_err(|e| e.to_string())
        } else {
            load_image(&path).map_err(|e| e.to_string()).map(|img| {
                let full = size_of(&img);
                let img = fit(img, Vec2::splat(MAX_SIDE as f32));
                if size_of(&img) != full {
                    self.hint = format!("{} {MAX_SIDE} px", tr("Picture too large. Its longer side was reduced to", "รูปใหญ่เกินไป จึงย่อลงให้ด้านยาวเหลือ"));
                }
                if img.pixels().any(|p| p[3] < 255) {
                    // White under it would be saved into a picture that is meant to be transparent.
                    return Doc::new(img);
                }
                let mut picture = Layer::new(stem(&path), img, Pos2::ZERO);
                picture.locked = true;
                on_white(picture)
            })
        };
        match doc {
            Ok(doc) => self.replace_doc(doc, Some(path).filter(|p| is_ora(p))),
            Err(e) => complain(&self.alert, tr("Could not open the file", "เปิดไฟล์ไม่ได้"), format!("{}\n{e}", path.display())),
        }
    }

    fn ask_open(&mut self) {
        if self.may_discard()
            && let Some(path) = rfd::FileDialog::new().add_filter(tr("Pictures and projects", "รูปภาพและโปรเจกต์"), &OPEN_TYPES).pick_file()
        {
            self.open(path);
        }
    }

    fn ask_place(&mut self) {
        let files = rfd::FileDialog::new().add_filter(tr("Pictures", "รูปภาพ"), &OPEN_TYPES[1..]).pick_files();
        self.place_files(files.unwrap_or_default(), self.doc.canvas().center());
    }

    /// Saves the project with its layers. True if it ended up on disk.
    fn save(&mut self, elsewhere: bool) -> bool {
        self.finish_text();
        let path = self.path.clone().filter(|_| !elsewhere).or_else(|| {
            let name = self.path.as_deref().map_or(tr("Untitled", "ภาพใหม่").into(), stem);
            let dialog = rfd::FileDialog::new().add_filter(tr("OpenRaster (keeps layers)", "OpenRaster (เก็บเลเยอร์)"), &["ora"]);
            dialog.set_file_name(format!("{name}.ora")).save_file()
        });
        let Some(path) = path else { return false };
        // Write beside the old file first, so a failure half-way cannot destroy it.
        let temp = path.with_extension("ora.tmp");
        let done = self.doc.to_ora().and_then(|data| {
            std::fs::write(&temp, data)?;
            Ok(std::fs::rename(&temp, &path)?)
        });
        if let Err(e) = done {
            let _ = std::fs::remove_file(&temp);
            complain(&self.alert, tr("Could not save", "บันทึกไม่สำเร็จ"), e);
            return false;
        }
        self.hint = format!("{}: {}", tr("Saved", "บันทึกแล้ว"), path.display());
        self.path = Some(path);
        self.unsaved = false;
        true
    }

    fn export(&mut self) {
        self.finish_text();
        let name = self.path.as_deref().map_or(tr("Untitled", "ภาพใหม่").into(), stem);
        let mut dialog = rfd::FileDialog::new().set_file_name(format!("{name}.png"));
        for (label, ext) in [("PNG", "png"), ("JPEG", "jpg"), ("WebP", "webp"), ("BMP", "bmp")] {
            dialog = dialog.add_filter(label, &[ext]);
        }
        if let Some(path) = dialog.save_file() {
            match save_image(flatten(&self.doc.layers, self.doc.canvas()), &path) {
                Ok(()) => self.hint = format!("{}: {}", tr("Exported", "ส่งออกแล้ว"), path.display()),
                Err(e) => complain(&self.alert, tr("Could not export", "ส่งออกไม่สำเร็จ"), e),
            }
        }
    }

    // ---- Placing pictures ----

    fn place_files(&mut self, files: Vec<PathBuf>, at: Pos2) {
        for (i, path) in files.iter().enumerate() {
            match load_image(path) {
                Ok(img) => self.place(img, stem(path), at + Vec2::splat(24.0 * i as f32)),
                Err(e) => complain(&self.alert, tr("Could not open the picture", "เปิดรูปไม่ได้"), format!("{}\n{e}", path.display())),
            }
        }
    }

    /// Adds a picture as its own layer centred on `at`, snapped and ready to drag.
    fn place(&mut self, img: RgbaImage, name: String, at: Pos2) {
        self.finish_text();
        let canvas = self.doc.canvas();
        let img = fit(img, canvas.size());
        let r = Rect::from_min_size((at - size_of(&img) / 2.0).round(), size_of(&img));
        let before = self.doc.clone();
        self.doc.add(Layer::new(name, img, r.min));
        self.lines = self.doc.snap_lines();
        let by = self.snap_by(r, false);
        self.guides = [None; 2];
        self.doc.layer().pos = (r.min + by).round();
        self.commit(before);
        self.tool = Tool::Move;
        self.sel = None;
    }

    fn take_drops(&mut self, ctx: &egui::Context) {
        let (files, moved, now) = ctx.input(|i| {
            let files: Vec<_> = i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect();
            let moved = i.events.iter().rev().find_map(|e| match e {
                Event::PointerMoved(p) => Some(*p),
                _ => None,
            });
            (files, moved, i.time)
        });
        if !files.is_empty() {
            self.dropped.extend(files);
            self.dropped_at = now;
        }
        if self.dropped.is_empty() || self.filling.is_some() {
            return;
        }
        // The pointer is not reported while files are dragged in, so the drop spot
        // is only known at the first movement after it.
        if moved.is_none() && now - self.dropped_at < 0.3 {
            ctx.request_repaint();
            return;
        }
        let canvas = self.doc.canvas();
        let at = moved.map(|p| self.to_doc(p)).filter(|p| canvas.contains(*p)).unwrap_or(canvas.center());
        let (projects, pictures): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.dropped).into_iter().partition(|p| is_ora(p));
        self.place_files(pictures, at);
        if let Some(p) = projects.into_iter().next()
            && self.may_discard()
        {
            self.open(p);
        }
    }

    // ---- Clipboard ----

    fn copy(&mut self) {
        let Some(area) = self.sel.or_else(|| self.doc.layer().ink()) else { return };
        let img = self.doc.layer().crop(area);
        let data = arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: img.into_raw().into(),
        };
        if let Err(e) = arboard::Clipboard::new().and_then(|mut c| c.set_image(data)) {
            complain(&self.alert, tr("Could not copy", "คัดลอกไม่สำเร็จ"), e);
        }
    }

    fn paste(&mut self) {
        let Ok(data) = arboard::Clipboard::new().and_then(|mut c| c.get_image()) else {
            self.hint = tr("There is no picture on the clipboard", "ไม่มีรูปในคลิปบอร์ด").into();
            return;
        };
        if let Some(img) = RgbaImage::from_raw(data.width as u32, data.height as u32, data.bytes.into_owned()) {
            self.paste_picture(img);
        }
    }

    /// Like in Paint, a picture larger than the canvas makes the canvas grow to hold it.
    fn paste_picture(&mut self, img: RgbaImage) {
        self.finish_text();
        let name = tr("Pasted", "รูปที่วาง").into();
        let (before, canvas) = (self.doc.clone(), self.doc.canvas());
        let grown = canvas.size().max(size_of(&img)).min(Vec2::splat(MAX_SIDE as f32));
        if grown == canvas.size() {
            let at = Some(self.to_doc(self.view.center())).filter(|p| canvas.contains(*p));
            return self.place(img, name, at.unwrap_or(canvas.center()));
        }
        self.doc.reframe(Rect::from_min_size(Pos2::ZERO, grown));
        let corner = (size_of(&img).min(grown) / 2.0).to_pos2();
        self.place(img, name, corner);
        // One step takes back both the picture and the growing.
        if let Some(step) = self.undo.last_mut() {
            *step = before;
        }
        self.fit_view = true;
    }

    /// Deletes the selected part, or with nothing selected removes the layer being moved.
    /// Cutting always uses `Clear`, so that pasting puts back exactly what was there.
    /// True if that changed the picture.
    fn delete(&mut self, erase: Erase) -> bool {
        if let Some(area) = self.sel {
            if erase == Erase::Clear {
                self.edit(|d| d.layer().clear(area));
                return true;
            }
            self.start_fill(erase, area);
            return self.finish_fill(QUICK);
        } else if self.tool == Tool::Move {
            self.remove_layer();
        }
        false
    }

    /// Deletes the selected part in the chosen way; until something else is done, `redo_erase`
    /// can change it. With nothing selected the whole picture goes, whatever the tool.
    fn erase(&mut self) {
        if self.sel.is_none() {
            self.hint = format!("{}: {}", tr("Deleted (Undo brings it back)", "ลบแล้ว (เลิกทำเพื่อเอากลับมา)"), self.doc.layer().name);
            if self.doc.layers.len() > 1 {
                self.remove_layer();
            } else {
                // There is always one layer, so empty it.
                self.edit(|d| {
                    let all = d.layer().rect();
                    d.layer().clear(all);
                });
            }
            return;
        }
        let done = self.delete(self.erase);
        self.erased = self.sel.map(|area| (area, self.doc.layer().id, done));
    }

    /// The way of deleting was changed: does the last deletion over in the new way.
    fn redo_erase(&mut self) {
        let Some((area, id, done)) = self.erased else { return };
        let busy = self.filling.is_some() || self.drag.is_some() || self.nudge.is_some() || self.typing.is_some();
        if busy || self.sel != Some(area) || self.doc.layer().id != id {
            return;
        }
        if done && let Some(before) = self.undo.pop() {
            // Put back only the pixels, to keep changes that are no undo step of their own.
            let old = &before.layers[before.active];
            let l = self.doc.layer();
            (l.img, l.rev, l.pos) = (old.img.clone(), old.rev, old.pos);
            self.unsaved = true;
        }
        self.hint.clear();
        self.erase();
    }

    /// Deletes on the side, on a copy of the layer, so that the window does not freeze.
    fn start_fill(&mut self, erase: Erase, area: Rect) {
        let (mut l, canvas) = (self.doc.layer().clone(), self.doc.canvas());
        let (feather, block) = (self.feather, self.block);
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, (send, result)) = (stop.clone(), mpsc::channel());
        std::thread::spawn(move || {
            let done = match erase {
                Erase::Clear => { l.clear(area); true }
                Erase::Soft => { l.clear_soft(area, feather, canvas); true }
                Erase::Blend | Erase::BlendText => l.blend(area, erase == Erase::BlendText, &stopped),
                Erase::Pixelate | Erase::PixelateText => l.pixelate(area, block, erase == Erase::PixelateText),
            };
            // Nobody listens any more after Cancel.
            let _ = send.send((l, done));
        });
        self.hint.clear();
        self.filling = Some(Filling { erase, result, stop });
    }

    /// Puts the result in if it comes within `wait`. True if that changed the picture.
    fn finish_fill(&mut self, wait: Duration) -> bool {
        let Some(filling) = &self.filling else { return false };
        let (erase, result) = (filling.erase, filling.result.recv_timeout(wait));
        if matches!(result, Err(mpsc::RecvTimeoutError::Timeout)) {
            return false;
        }
        self.filling = None;
        match result {
            Ok((l, true)) => {
                self.edit(|d| *d.layer() = l);
                self.erased = self.sel.map(|area| (area, self.doc.layer().id, true));
                return true;
            }
            Ok(_) if matches!(erase, Erase::BlendText | Erase::PixelateText) => {
                self.hint = tr("Found no text there on this layer", "ไม่พบข้อความตรงนี้บนเลเยอร์ที่เลือก").into();
            }
            Ok(_) => self.hint = tr("Nothing around it on this layer to fill it with", "รอบ ๆ บนเลเยอร์นี้ไม่มีภาพให้นำมาเติม").into(),
            Err(_) => self.hint = tr("Could not delete this part", "ลบส่วนนี้ไม่สำเร็จ").into(),
        }
        false
    }

    fn cancel_fill(&mut self) {
        if let Some(filling) = self.filling.take() {
            filling.stop.store(true, Ordering::Relaxed);
            self.erased = None;
            self.hint = tr("Cancelled, nothing was deleted", "ยกเลิกแล้ว ไม่มีอะไรถูกลบ").into();
        }
    }

    fn filling_window(&mut self, ctx: &egui::Context) {
        if self.filling.is_none() {
            return;
        }
        // Only now, so that a key pressed before the result shows does not act on it.
        self.finish_fill(Duration::ZERO);
        if self.filling.is_none() {
            ctx.request_repaint();
            return;
        }
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(20.0);
        egui::Modal::new("filling".into()).frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                // It keeps the window drawing, which is when the result gets picked up.
                ui.spinner();
                ui.label(tr("Deleting…", "กำลังลบ…"));
                ui.add_space(24.0);
                cancel |= ui.add(Button::new(tr("Cancel", "ยกเลิก")).min_size(vec2(80.0, 32.0))).clicked();
            });
        });
        if cancel {
            self.cancel_fill();
        }
    }

    fn remove_layer(&mut self) {
        if self.doc.layers.len() > 1 {
            self.edit(|d| {
                d.layers.remove(d.active);
                d.active = d.active.saturating_sub(1);
            });
        }
    }

    fn duplicate(&mut self) {
        self.edit(|d| {
            let l = d.layer().clone();
            let mut copy = Layer::new(format!("{} {}", l.name, tr("(copy)", "(สำเนา)")), RgbaImage::new(1, 1), l.pos);
            (copy.img, copy.opacity, copy.visible) = (l.img, l.opacity, l.visible);
            d.add(copy);
        });
    }

    fn new_layer(&mut self) {
        self.edit(|d| {
            let name = format!("{} {}", tr("Layer", "เลเยอร์"), d.layers.len());
            d.add(Layer::new(name, RgbaImage::new(d.w, d.h), Pos2::ZERO));
        });
    }

    // ---- Drawing gestures, in canvas coordinates ----

    fn to_doc(&self, p: Pos2) -> Pos2 {
        ((p - self.origin) / self.zoom).to_pos2()
    }

    fn to_screen(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.origin + r.min.to_vec2() * self.zoom, self.origin + r.max.to_vec2() * self.zoom)
    }

    /// How far to nudge `r` so it lines up with something. Also sets the guides to show.
    fn snap_by(&mut self, r: Rect, free: bool) -> Vec2 {
        self.guides = [None; 2];
        if free || !self.snap {
            return Vec2::ZERO;
        }
        let grid = self.grid_on.then_some(self.grid);
        let reach = REACH / self.zoom;
        let x = doc::snap_axis(&[r.min.x, r.max.x, r.center().x], &self.lines[0], grid, reach);
        let y = doc::snap_axis(&[r.min.y, r.max.y, r.center().y], &self.lines[1], grid, reach);
        self.guides = [x.map(|s| s.1), y.map(|s| s.1)];
        vec2(x.map_or(0.0, |s| s.0), y.map_or(0.0, |s| s.0))
    }

    fn snap_point(&mut self, p: Pos2, free: bool) -> Pos2 {
        (p + self.snap_by(Rect::from_min_max(p, p), free)).round()
    }

    fn color(&self, secondary: bool) -> Rgba<u8> {
        let mut c = self.colors[usize::from(secondary)];
        c[3] = (f32::from(c[3]) * self.opacity).round() as u8;
        Rgba(c)
    }

    fn handles(ink: Rect) -> [(Pos2, Pos2); 4] {
        [
            (ink.left_top(), ink.right_bottom()),
            (ink.right_top(), ink.left_bottom()),
            (ink.left_bottom(), ink.right_top()),
            (ink.right_bottom(), ink.left_top()),
        ]
    }

    fn handle_at(&mut self, p: Pos2) -> Option<(Pos2, Pos2)> {
        if self.doc.layer().locked || !self.doc.layer().visible {
            return None;
        }
        let reach = REACH / self.zoom;
        Self::handles(self.active_ink()?).into_iter().find(|(c, _)| (*c - p).abs().max_elem() <= reach)
    }

    /// The knobs around the canvas, corners first, each with the edges it moves: -1 is left or
    /// top, 1 right or bottom, 0 neither. They sit outside, clear of the picture's own handles.
    fn canvas_knobs(&self) -> [(Pos2, Vec2); 8] {
        let r = match &self.drag {
            Some((Drag::Canvas { to, .. }, _)) => *to,
            _ => self.doc.canvas(),
        };
        let ways = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)];
        ways.map(|(x, y)| {
            let way = vec2(x, y);
            (r.center() + way * (r.size() / 2.0 + Vec2::splat(9.0 / self.zoom)), way)
        })
    }

    fn canvas_knob_at(&self, p: Pos2) -> Option<Vec2> {
        let knobs = self.canvas_knobs().into_iter();
        knobs.map(|(c, way)| ((c - p).abs().max_elem() * self.zoom, way)).find(|k| k.0 <= 7.0).map(|k| k.1)
    }

    fn active_ink(&mut self) -> Option<Rect> {
        let l = &self.doc.layers[self.doc.active];
        if self.ink.is_none_or(|(rev, pos, _)| (rev, pos) != (l.rev, l.pos)) {
            self.ink = Some((l.rev, l.pos, l.ink()));
        }
        self.ink.and_then(|i| i.2)
    }

    /// The layer a click at `p` means: the topmost movable one with something there,
    /// else the active one if `p` is inside its bounds.
    fn layer_at(&mut self, p: Pos2) -> Option<usize> {
        let movable = |l: &Layer| l.visible && !l.locked;
        let hit = self.doc.layers.iter().rposition(|l| movable(l) && l.alpha_at(p) > 8);
        hit.or_else(|| {
            let inside = self.active_ink().is_some_and(|r| r.contains(p));
            (inside && movable(self.doc.layer())).then_some(self.doc.active)
        })
    }

    /// Makes the layer seen at `p` the active one, locked or not. Again at the same spot goes
    /// on to the one below it. The locked background only comes from the panel, so that a
    /// click beside the pictures does not end up painting on it or deleting it.
    fn pick_layer(&mut self, p: Pos2) {
        if !self.doc.canvas().contains(p) {
            return;
        }
        let layers = self.doc.layers.iter().enumerate().rev();
        let seen: Vec<_> = layers.filter(|(i, l)| l.visible && !(*i == 0 && l.locked) && l.alpha_at(p) > 8).map(|(i, _)| i).collect();
        let next = seen.iter().position(|i| *i == self.doc.active).map_or(0, |at| (at + 1) % seen.len());
        if let Some(i) = seen.get(next) {
            self.doc.active = *i;
            self.sel = None;
            self.hint = format!("{}: {}", tr("Selected layer", "เลือกเลเยอร์"), self.doc.layer().name);
        }
    }

    fn press(&mut self, p: Pos2, secondary: bool, free: bool) {
        self.hint.clear();
        let canvas = self.doc.canvas();
        if let Some(way) = self.canvas_knob_at(p) {
            self.lines = self.doc.snap_lines();
            self.drag = Some((Drag::Canvas { way, to: canvas }, self.doc.clone()));
            return;
        }
        let paints = !matches!(self.tool, Tool::Move | Tool::Pick | Tool::Text);
        if paints && !self.doc.layer().visible {
            self.hint = tr("This layer is hidden. Show it to draw on it.", "เลเยอร์นี้ถูกซ่อนอยู่ กดแสดงก่อนจึงจะวาดได้").into();
            return;
        }
        self.lines = self.doc.snap_lines();
        let before = self.doc.clone();
        let drag = match self.tool {
            Tool::Pick => {
                if canvas.contains(p) {
                    let at = Rect::from_min_size(p.floor(), Vec2::splat(1.0));
                    let c = flatten(&self.doc.layers, at).get_pixel(0, 0).0;
                    if c[3] > 0 {
                        self.colors[usize::from(secondary)] = c;
                    }
                }
                return;
            }
            Tool::Fill => {
                if canvas.contains(p) && p.x < canvas.max.x && p.y < canvas.max.y {
                    let seen = flatten(&self.doc.layers, canvas);
                    let mask = flood(&seen, p.x as u32, p.y as u32, self.tolerance);
                    let (ink, w) = (Ink::Color(self.color(secondary)), self.doc.w);
                    self.edit(|d| {
                        let l = d.layer();
                        l.cover(canvas);
                        let mut stroke = Stroke::new(l);
                        l.paint(&mut stroke, canvas, ink, |q| {
                            if canvas.contains(q) { f32::from(mask[(q.y as u32 * w + q.x as u32) as usize]) } else { 0.0 }
                        });
                    });
                }
                return;
            }
            Tool::Text => {
                let at = self.snap_point(p, free);
                self.guides = [None; 2];
                self.doc.add(Layer::new(tr("Text", "ข้อความ"), RgbaImage::new(1, 1), at));
                self.typing = Some(Typing { before, at, text: String::new(), focused: false, shown: None });
                return;
            }
            Tool::Move => {
                if let Some((corner, anchor)) = self.handle_at(p)
                    && let Some(ink) = self.active_ink()
                {
                    Drag::Resize { anchor, corner, ink, to: ink }
                } else if let Some(i) = self.layer_at(p) {
                    self.doc.active = i;
                    // Now the picture is what is selected, so that is what Backspace deletes.
                    self.sel = None;
                    self.lines = self.doc.snap_lines();
                    let Some(ink) = self.active_ink() else { return };
                    Drag::Move { grab: p, from: self.doc.layer().pos, ink, lifted: false }
                } else {
                    self.pick_layer(p);
                    self.hint = tr("Nothing to move here (unlock locked layers first)", "ไม่มีรูปที่ย้ายได้ตรงนี้ (เลเยอร์ที่ล็อกต้องปลดล็อกก่อน)").into();
                    return;
                }
            }
            Tool::Select => {
                let old = self.sel.take();
                if let Some(sel) = old.filter(|s| s.contains(p))
                    && self.doc.lift(sel)
                    && let Some(ink) = self.active_ink()
                {
                    self.tool = Tool::Move;
                    self.lines = self.doc.snap_lines();
                    Drag::Move { grab: p, from: self.doc.layer().pos, ink, lifted: true }
                } else {
                    // With something selected, a click only lets go of that.
                    Drag::Select { from: self.snap_point(p, free), click: old.is_none().then_some(p) }
                }
            }
            tool => {
                let shape = !matches!(tool, Tool::Brush | Tool::Eraser);
                let from = if shape { self.snap_point(p, free) } else { p };
                let ink = if tool == Tool::Eraser { Ink::Erase(self.opacity) } else { Ink::Color(self.color(secondary)) };
                let l = self.doc.layer();
                l.cover(canvas);
                Drag::Paint { stroke: Stroke::new(l), from, area: Rect::NOTHING, ink }
            }
        };
        self.drag = Some((drag, before));
    }

    fn drag_to(&mut self, path: &[Pos2], shift: bool, free: bool) {
        let Some((mut drag, before)) = self.drag.take() else { return };
        let p = path[path.len() - 1];
        match &mut drag {
            Drag::Paint { stroke, from, area, ink } => {
                let freehand = matches!(self.tool, Tool::Brush | Tool::Eraser);
                let end = if freehand { p } else { self.shape_end(*from, p, shift, free) };
                let (r, hardness, tool, filled) = (self.size / 2.0, self.hardness, self.tool, self.filled);
                let (w, mirror) = (self.doc.w as f32, self.mirror);
                let layer = self.doc.layer();
                let (id, rev) = (layer.id, layer.rev);
                let mut touched = Rect::NOTHING;
                if freehand {
                    for &to in path {
                        // A one-pixel brush sits on whole pixels, or it would smear over two.
                        let on = |q: Pos2| if r <= 0.5 { q.floor() + Vec2::splat(0.5) } else { q };
                        let (a, b) = (on(*from), on(to));
                        let flip = |q: Pos2| pos2(w - q.x, q.y);
                        for (a, b) in [(a, b), (flip(a), flip(b))].into_iter().take(1 + usize::from(mirror)) {
                            let part = Rect::from_two_pos(a, b).expand(r + 1.0);
                            touched = touched.union(layer.paint(stroke, part, *ink, |q| {
                                let t = (r + 0.5 - doc::to_segment(q, a, b)) / (r * (1.0 - hardness) + 1.0);
                                let t = t.clamp(0.0, 1.0);
                                t * t * (3.0 - 2.0 * t)
                            }));
                        }
                        *from = to;
                    }
                } else {
                    stroke.restore(layer, *area);
                    let shape = Rect::from_two_pos(*from, end);
                    // Odd widths centre on a pixel instead of between two.
                    let mid = Vec2::splat(if r.fract() == 0.5 { 0.5 } else { 0.0 });
                    let now = layer.paint(stroke, shape.expand(r + 2.0), *ink, |q| {
                        let d = match tool {
                            Tool::Line => return r + 0.5 - doc::to_segment(q, *from + mid, end + mid),
                            Tool::Rect => doc::to_box(q, shape),
                            _ => doc::to_ellipse(q, shape),
                        };
                        // Outlines are drawn inside the shape, so its edge is where you snapped it.
                        0.5 - if filled { d } else { (d + r).abs() - r }
                    });
                    touched = area.union(now);
                    *area = now;
                }
                self.painted = Some(match self.painted {
                    Some((i, r, old)) if i == id => (i, r, old.union(touched)),
                    _ => (id, rev, touched),
                });
            }
            Drag::Move { grab, from, ink, .. } => {
                let by = p - *grab;
                let by = by + self.snap_by(ink.translate(by), free);
                self.doc.layer().pos = (*from + by).round();
            }
            Drag::Resize { anchor, corner, ink, to } => {
                let at = p + self.snap_by(Rect::from_min_max(p, p), free);
                let way = signs(*corner - *anchor);
                let mut size = (at - *anchor) * way;
                if !shift {
                    size = ink.size() * (size / ink.size()).max_elem();
                }
                let size = size.round().clamp(Vec2::splat(1.0), Vec2::splat(MAX_SIDE as f32));
                *to = Rect::from_two_pos(*anchor, *anchor + size * way);
                // Keeping the proportions follows one axis, so only its guide is true.
                let edge = *anchor + size * way;
                self.guides[0] = self.guides[0].filter(|g| (g - edge.x).abs() < 1.0);
                self.guides[1] = self.guides[1].filter(|g| (g - edge.y).abs() < 1.0);
            }
            Drag::Select { from, .. } => {
                let end = self.snap_point(p, free);
                self.sel = Some(Rect::from_two_pos(*from, end).intersect(self.doc.canvas()));
            }
            Drag::Canvas { way, to } => {
                let (at, max) = (self.snap_point(p, free), MAX_SIDE as f32);
                if way.x < 0.0 { to.min.x = at.x.clamp(to.max.x - max, to.max.x - 1.0) }
                if way.x > 0.0 { to.max.x = at.x.clamp(to.min.x + 1.0, to.min.x + max) }
                if way.y < 0.0 { to.min.y = at.y.clamp(to.max.y - max, to.max.y - 1.0) }
                if way.y > 0.0 { to.max.y = at.y.clamp(to.min.y + 1.0, to.min.y + max) }
                // An edge that stays put has no guide.
                self.guides = [self.guides[0].filter(|_| way.x != 0.0), self.guides[1].filter(|_| way.y != 0.0)];
            }
        }
        self.drag = Some((drag, before));
    }

    fn shape_end(&mut self, from: Pos2, p: Pos2, shift: bool, free: bool) -> Pos2 {
        let d = p - from;
        if !shift {
            return self.snap_point(p, free);
        }
        self.guides = [None; 2];
        if self.tool == Tool::Line {
            let step = std::f32::consts::FRAC_PI_4;
            return (from + Vec2::angled((d.angle() / step).round() * step) * d.length()).round();
        }
        (from + signs(d) * d.abs().max_elem()).round()
    }

    fn release(&mut self) {
        let Some((drag, before)) = self.drag.take() else { return };
        self.guides = [None; 2];
        let changed = match drag {
            Drag::Paint { .. } => true,
            Drag::Move { from, lifted, .. } => lifted || self.doc.layer().pos != from,
            Drag::Resize { ink, to, .. } => {
                if to != ink {
                    self.doc.layer().resize(ink, to);
                }
                to != ink
            }
            Drag::Select { click, .. } => {
                self.sel = self.sel.filter(|s| s.is_positive());
                if let Some(p) = click.filter(|_| self.sel.is_none()) {
                    self.pick_layer(p);
                }
                false
            }
            Drag::Canvas { to, .. } => {
                let changed = to != self.doc.canvas();
                if changed {
                    self.doc.reframe(to);
                    self.sel = None;
                    // The canvas starts elsewhere now; keep the picture where it is on the screen.
                    self.origin += to.min.to_vec2() * self.zoom;
                }
                changed
            }
        };
        if changed {
            self.commit(before);
        }
    }

    fn finish_text(&mut self) {
        let Some(t) = self.typing.take() else { return };
        if t.text.trim().is_empty() {
            self.doc = t.before;
        } else {
            let name = t.text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
            self.doc.layer().name = name.chars().take(24).collect();
            self.commit(t.before);
            self.tool = Tool::Move;
        }
    }

    /// Esc: drops whatever is half done.
    fn cancel(&mut self) {
        if let Some((_, before)) = self.drag.take() {
            self.doc = before;
            self.guides = [None; 2];
        } else if let Some(t) = self.typing.take() {
            self.doc = t.before;
        }
        self.sel = None;
    }

    // ---- Keyboard ----

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.cancel();
        }
        if self.drag.is_some() {
            return;
        }
        // Shift versions first: the plain ones match them too.
        let (shifted, plain): (Vec<_>, Vec<_>) = menu::items()
            .filter_map(|(action, _, keys)| Some((action, keys?)))
            .partition(|(_, keys)| keys.modifiers.shift);
        for (action, keys) in shifted.into_iter().chain(plain) {
            if ctx.input_mut(|i| i.consume_shortcut(&keys)) && self.state_of(action).0 {
                self.act(action);
            }
        }

        let (copy, cut, mut paste) = ctx.input(|i| {
            (i.events.contains(&Event::Copy), i.events.contains(&Event::Cut), false)
        });
        // egui swallows the Cmd+V press and reports only text, so a picture in the
        // clipboard shows up as a V that is released without having been pressed.
        ctx.input(|i| for e in &i.events {
            if let Event::Key { key: Key::V, pressed, .. } = e {
                // On a Mac the menu bar takes Cmd+V and does the pasting itself.
                paste |= !pressed && !self.v_down && self.menu_in_window();
                self.v_down = *pressed;
            }
        });
        if copy || cut { self.copy() }
        if cut { self.delete(Erase::Clear); }
        if paste { self.paste() }

        // Only a fresh press: holding the key would delete one layer after another.
        let delete = ctx.input(|i| i.events.iter().any(|e| {
            matches!(e, Event::Key { key: Key::Delete | Key::Backspace, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none())
        }));
        if delete { self.erase() }
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if pressed(Key::X) { self.colors.swap(0, 1) }
        if pressed(Key::OpenBracket) { self.size = (self.size / 1.25).floor().max(1.0) }
        if pressed(Key::CloseBracket) { self.size = (self.size * 1.25).ceil().min(300.0) }
        for (tool, key, ..) in TOOLS {
            if pressed(key) { self.tool = tool }
        }
    }

    /// Moves the layer with the arrow keys: a tap is one pixel (Shift: one grid step),
    /// holding on speeds up. The whole hold is one undo step.
    fn nudge(&mut self, ctx: &egui::Context, allowed: bool) {
        let (dir, mods, dt) = ctx.input(|i| {
            let on = |k| f32::from(u8::from(i.key_down(k) || i.key_pressed(k)));
            let dir = vec2(on(Key::ArrowRight) - on(Key::ArrowLeft), on(Key::ArrowDown) - on(Key::ArrowUp));
            (dir, i.modifiers, i.stable_dt.min(0.1))
        });
        let layer = self.doc.layer();
        let movable = allowed && !mods.command && !layer.locked && layer.visible;
        if !movable || self.tool != Tool::Move || self.drag.is_some() || dir == Vec2::ZERO {
            if let Some(n) = self.nudge.take() {
                self.commit(n.before);
            }
            return;
        }
        if let Some(n) = &mut self.nudge {
            n.held += dt;
            let t = n.held - 0.25;
            if t > 0.0 {
                n.rest += dir * nudge_speed(t) * dt;
                let whole = vec2(n.rest.x.trunc(), n.rest.y.trunc());
                n.rest -= whole;
                self.doc.layer().pos += whole;
            }
        } else {
            let before = self.doc.clone();
            self.doc.layer().pos += dir * if mods.shift { self.grid } else { 1.0 };
            self.nudge = Some(Nudge { before, held: 0.0, rest: Vec2::ZERO });
        }
        ctx.request_repaint();
    }

    fn select_all(&mut self) {
        self.sel = Some(self.doc.canvas());
        self.tool = Tool::Select;
    }

    fn ask_new(&mut self) {
        if self.may_discard() {
            let clip = clip_size();
            // Whoever copied a picture most likely wants to paste it into the new image.
            let [w, h] = clip.unwrap_or([self.doc.w, self.doc.h]);
            self.dialog = Some(SizeDialog { w, h, clip, new: true, scale: false });
        }
    }

    fn zoom_around(&mut self, p: Pos2, factor: f32) {
        let zoom = (self.zoom * factor).clamp(0.02, 64.0);
        self.origin = p + (self.origin - p) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    // ---- Updates ----

    fn take_news(&mut self) {
        let Some(news) = self.updates.news() else { return };
        let say = |title: &str| self.alert.clone().set_title(title);
        match news {
            News::Newest => {
                let text = tr("This is the newest version", "ใช้เวอร์ชันล่าสุดอยู่แล้ว");
                say(text).set_description(concat!("RSPaint ", env!("CARGO_PKG_VERSION"))).show();
            }
            News::Found(v) if matches!(self.updates.state, State::Found(_)) => {
                let (yes, later) = (tr("Update", "อัปเดต"), tr("Later", "ไว้ทีหลัง"));
                let answer = say(&format!("RSPaint {v}"))
                    .set_description(tr("There is a new version. Get it now?", "มีเวอร์ชันใหม่ ดาวน์โหลดเลยไหม?"))
                    .set_buttons(rfd::MessageButtons::OkCancelCustom(yes.into(), later.into()))
                    .show();
                if answer == rfd::MessageDialogResult::Ok || answer == rfd::MessageDialogResult::Custom(yes.into()) {
                    self.get_update();
                }
            }
            // The status bar shows that it is being fetched.
            News::Found(_) => {}
            News::Ready(v) => {
                self.hint = format!("RSPaint {v}: {}", tr("goes in when you close the app", "จะติดตั้งให้ตอนปิดแอป"));
            }
            News::Failed(e) => self.hint = format!("{}: {e}", tr("Could not update", "อัปเดตไม่สำเร็จ")),
        }
    }

    fn get_update(&mut self) {
        let State::Found(v) = self.updates.state else { return };
        if update::can_install() {
            self.updates.fetch(v);
        } else {
            self.updates.open_page();
        }
    }

    /// In the bottom right corner while there is a new version.
    fn update_button(&mut self, ui: &mut Ui) {
        let (glyph, text, tip) = match &self.updates.state {
            State::Found(v) => (icons::DOWNLOAD_SIMPLE, format!("{} {v}", tr("Update to", "อัปเดตเป็น")), ""),
            State::Fetching(v, _) => {
                ui.label(format!("{} {v}…", tr("Downloading", "กำลังดาวน์โหลด")));
                ui.spinner();
                ui.separator();
                return;
            }
            State::Ready(v, _) => {
                let later = tr("Or keep working: it goes in when you close the app", "หรือทำงานต่อได้เลย จะติดตั้งให้ตอนปิดแอป");
                (icons::ARROW_CLOCKWISE, format!("{} {v}", tr("Restart to get", "เปิดใหม่เพื่อใช้")), later)
            }
            State::Idle | State::Checking { .. } => return,
        };
        let main = ui.visuals().selection;
        let text = egui::RichText::new(format!("{glyph}  {text}")).color(main.stroke.color);
        let mut r = ui.add_enabled(self.filling.is_none(), Button::new(text).fill(main.bg_fill));
        if !tip.is_empty() {
            r = r.on_hover_text(tip);
        }
        if r.clicked() {
            if matches!(self.updates.state, State::Found(_)) {
                self.get_update();
            } else {
                self.updates.restart = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ui.separator();
    }

    // ---- Screen ----

    /// Whether a menu item can be used now, and whether it is ticked.
    fn state_of(&self, action: Action) -> (bool, bool) {
        use Action::*;
        let idle = self.typing.is_none() && self.dialog.is_none() && self.filling.is_none() && self.drag.is_none();
        let on = match action {
            Quit => true,
            Undo => idle && !self.undo.is_empty(),
            Redo => idle && !self.redo.is_empty(),
            Deselect | Crop => idle && self.sel.is_some(),
            CheckUpdate => idle && matches!(self.updates.state, State::Idle | State::Found(_)),
            FlipX | FlipY | TurnRight | TurnLeft => idle && !self.doc.layers[self.doc.active].locked,
            _ => idle,
        };
        let ticked = match action {
            Grid => self.grid_on,
            Snap => self.snap,
            Layers => self.show_layers,
            English => !lang::thai(),
            Thai => lang::thai(),
            AutoUpdate => self.updates.auto,
            _ => false,
        };
        (on, ticked)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::New => self.ask_new(),
            Action::Open => self.ask_open(),
            Action::Place => self.ask_place(),
            Action::Save => drop(self.save(false)),
            Action::SaveAs => drop(self.save(true)),
            Action::Export => self.export(),
            Action::Undo => self.step(true),
            Action::Redo => self.step(false),
            Action::Cut => {
                self.copy();
                self.delete(Erase::Clear);
            }
            Action::Copy => self.copy(),
            Action::Paste => self.paste(),
            Action::SelectAll => self.select_all(),
            Action::Deselect => self.sel = None,
            Action::Resize => {
                self.dialog = Some(SizeDialog { w: self.doc.w, h: self.doc.h, clip: None, new: false, scale: true });
            }
            Action::Crop => self.crop_to_selection(),
            Action::NewLayer => self.new_layer(),
            Action::Duplicate => self.duplicate(),
            Action::FlipX => self.edit(|d| d.layer().turn(imageops::flip_horizontal)),
            Action::FlipY => self.edit(|d| d.layer().turn(imageops::flip_vertical)),
            Action::TurnRight => self.edit(|d| d.layer().turn(imageops::rotate90)),
            Action::TurnLeft => self.edit(|d| d.layer().turn(imageops::rotate270)),
            Action::Grid => self.grid_on = !self.grid_on,
            Action::Snap => self.snap = !self.snap,
            Action::Layers => self.show_layers = !self.show_layers,
            Action::Fit => self.fit_view = true,
            Action::Actual => self.zoom_around(self.view.center(), 1.0 / self.zoom),
            Action::English | Action::Thai => {
                lang::set_thai(action == Action::Thai);
                self.lang_picked = true;
                self.hint = welcome();
            }
            Action::Help => self.show_help = true,
            Action::CheckUpdate => self.updates.check(true),
            Action::AutoUpdate => {
                self.updates.auto = !self.updates.auto;
                if self.updates.auto && matches!(self.updates.state, State::Found(_)) && update::can_install() {
                    self.get_update();
                }
            }
            // Needs the window, so `ui` deals with it.
            Action::Quit => {}
        }
    }

    fn menu_in_window(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.menu.is_none();
        #[cfg(not(target_os = "macos"))]
        true
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, items) in menu::MENUS {
                ui.menu_button(tr(title.0, title.1), |ui| {
                    for item in items {
                        let Some((action, label, keys)) = *item else {
                            ui.separator();
                            continue;
                        };
                        let (on, ticked) = self.state_of(action);
                        let keys = keys.map(|k| ui.ctx().format_shortcut(&k)).unwrap_or_default();
                        if ui.add_enabled(on, Button::selectable(ticked, tr(label.0, label.1)).shortcut_text(keys)).clicked() {
                            self.act(action);
                        }
                    }
                });
            }
        });
    }

    fn help_window(&mut self, ctx: &egui::Context) {
        egui::Window::new(tr("Tools and Shortcuts", "เครื่องมือและปุ่มลัด")).open(&mut self.show_help).resizable(false).show(ctx, |ui| {
            egui::Grid::new("help").striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                for (_, key, glyph, name, tip) in TOOLS {
                    ui.label(egui::RichText::new(glyph).size(18.0));
                    ui.strong(key.name());
                    ui.label(tr(name.0, name.1));
                    ui.label(tr(tip.0, tip.1));
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label(tr("Space + drag or two fingers = pan     Pinch = zoom     Hold Alt = no snapping     X = swap colors     [ ] = brush size", "Space + ลาก หรือสองนิ้ว = เลื่อนภาพ     จีบนิ้ว = ซูม     Alt ค้าง = ปิด Snap ชั่วคราว     X = สลับสี     [ ] = ขนาดแปรง"));
            let keys = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
            ui.label(format!("{keys} + {}", tr("click = select the layer under the mouse, with any tool", "คลิก = เลือกเลเยอร์ใต้เมาส์ ใช้ได้กับทุกเครื่องมือ")));
            ui.label(tr("Drag a white square around the image to make its background larger or smaller", "ลากจุดสี่เหลี่ยมสีขาวรอบภาพ เพื่อขยายหรือลดพื้นหลัง"));
        });
    }

    fn tool_button(&mut self, ui: &mut Ui, tool: Tool, side: f32) {
        let Some((_, key, glyph, name, tip)) = TOOLS.into_iter().find(|t| t.0 == tool) else { return };
        if icon(ui, self.tool == tool, glyph, side, &format!("{}  ({})", tr(name.0, name.1), key.name()), tr(tip.0, tip.1)).clicked() {
            self.finish_text();
            self.tool = tool;
            if tool != Tool::Select {
                self.sel = None;
            }
        }
    }

    fn ribbon(&mut self, ui: &mut Ui, busy: bool) {
        group(ui, tr("File", "ไฟล์"), |ui| {
            let mut quick = |ui: &mut Ui, action: Action, glyph: &str, name: &str| {
                let keys = menu::items().find(|i| i.0 == action).and_then(|i| i.2);
                let tip = keys.map(|k| ui.ctx().format_shortcut(&k)).unwrap_or_default();
                let on = self.state_of(action).0;
                if ui.add_enabled_ui(on, |ui| icon(ui, false, glyph, SMALL, name, &tip)).inner.clicked() {
                    self.act(action);
                }
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                ui.horizontal(|ui| {
                    quick(ui, Action::Open, icons::FOLDER_OPEN, tr("Open", "เปิด"));
                    quick(ui, Action::Save, icons::FLOPPY_DISK, tr("Save", "บันทึก"));
                });
                ui.horizontal(|ui| {
                    quick(ui, Action::Undo, icons::ARROW_U_UP_LEFT, tr("Undo", "เลิกทำ"));
                    quick(ui, Action::Redo, icons::ARROW_U_UP_RIGHT, tr("Redo", "ทำซ้ำ"));
                });
            });
        });
        group(ui, tr("Selection", "การเลือก"), |ui| {
            self.tool_button(ui, Tool::Select, BIG);
            self.tool_button(ui, Tool::Move, BIG);
            let old = (self.erase, self.feather, self.block);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.x = 36.0;
                    ui.label(egui::RichText::new(tr("When deleting", "เมื่อกดลบ")).size(11.0));
                    let blocks = matches!(self.erase, Erase::Pixelate | Erase::PixelateText);
                    let (value, range, tip) = if blocks {
                        (&mut self.block, 4.0..=100.0, tr("Size of the blocks (drag, or double-click to type)", "ขนาดของเม็ดสี (ลากหรือดับเบิลคลิกเพื่อพิมพ์)"))
                    } else {
                        (&mut self.feather, 1.0..=200.0, tr("Width of the soft edge (drag, or double-click to type)", "ความกว้างของขอบฟุ้ง (ลากหรือดับเบิลคลิกเพื่อพิมพ์)"))
                    };
                    ui.add_enabled(blocks || self.erase == Erase::Soft, egui::DragValue::new(value).range(range).fixed_decimals(0).suffix(" px")).on_hover_text(tip);
                });
                let (_, name, tip) = ERASES[self.erase as usize];
                egui::ComboBox::from_id_salt("erase").selected_text(tr(name.0, name.1)).width(120.0).show_ui(ui, |ui| {
                    for (erase, name, tip) in ERASES {
                        ui.selectable_value(&mut self.erase, erase, tr(name.0, name.1)).on_hover_text(tr(tip.0, tip.1));
                    }
                }).response.on_hover_text(tr(tip.0, tip.1));
            });
            if old != (self.erase, self.feather, self.block) {
                self.redo_erase();
            }
        });
        group(ui, tr("Image", "รูปภาพ"), |ui| {
            if busy { ui.disable() }
            if icon(ui, false, icons::IMAGE, BIG, tr("Place picture as a layer", "วางรูปเป็นเลเยอร์"), tr("Or drop picture files onto the canvas", "หรือลากไฟล์รูปมาวางบนภาพ")).clicked() {
                self.ask_place();
            }
            let free = !self.doc.layer().locked;
            let mut turn: Option<fn(&RgbaImage) -> RgbaImage> = None;
            let mut crop = false;
            let mut act = |ui: &mut Ui, glyph, name, f: fn(&RgbaImage) -> RgbaImage| {
                let tip = if free { "" } else { tr("This layer is locked", "เลเยอร์นี้ล็อกอยู่") };
                if ui.add_enabled_ui(free, |ui| icon(ui, false, glyph, SMALL, name, tip)).inner.clicked() {
                    turn = Some(f);
                }
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                ui.horizontal(|ui| {
                    let on = self.sel.is_some();
                    crop = ui.add_enabled_ui(on, |ui| icon(ui, false, icons::CROP, SMALL, tr("Crop to selection", "ครอบตัดตามพื้นที่ที่เลือก"), "")).inner.clicked();
                    act(ui, icons::ARROW_COUNTER_CLOCKWISE, tr("Rotate left 90°", "หมุนซ้าย 90°"), imageops::rotate270);
                    act(ui, icons::ARROW_CLOCKWISE, tr("Rotate right 90°", "หมุนขวา 90°"), imageops::rotate90);
                });
                ui.horizontal(|ui| {
                    if icon(ui, false, icons::RESIZE, SMALL, tr("Resize image", "ปรับขนาดภาพ"), "").clicked() {
                        self.dialog = Some(SizeDialog { w: self.doc.w, h: self.doc.h, clip: None, new: false, scale: true });
                    }
                    act(ui, icons::FLIP_HORIZONTAL, tr("Flip horizontally", "พลิกซ้าย-ขวา"), imageops::flip_horizontal);
                    act(ui, icons::FLIP_VERTICAL, tr("Flip vertically", "พลิกบน-ล่าง"), imageops::flip_vertical);
                });
            });
            if let Some(f) = turn {
                self.edit(|d| d.layer().turn(f));
            }
            if crop {
                self.crop_to_selection();
            }
        });
        group(ui, tr("Tools", "เครื่องมือ"), |ui| {
            self.tool_button(ui, Tool::Brush, BIG);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                ui.horizontal(|ui| {
                    self.tool_button(ui, Tool::Eraser, SMALL);
                    self.tool_button(ui, Tool::Fill, SMALL);
                    self.tool_button(ui, Tool::Text, SMALL);
                });
                ui.horizontal(|ui| {
                    self.tool_button(ui, Tool::Pick, SMALL);
                    let tip = tr("Brush and eraser draw on both sides at once, like a mirror", "แปรงและยางลบวาดสองฝั่งพร้อมกันแบบกระจก");
                    if icon(ui, self.mirror, icons::SQUARE_SPLIT_HORIZONTAL, SMALL, tr("Mirror drawing", "วาดสมมาตร"), tip).clicked() {
                        self.mirror = !self.mirror;
                    }
                });
            });
        });
        group(ui, tr("Shapes", "รูปทรง"), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                ui.horizontal(|ui| {
                    self.tool_button(ui, Tool::Line, SMALL);
                    self.tool_button(ui, Tool::Rect, SMALL);
                    self.tool_button(ui, Tool::Ellipse, SMALL);
                });
                ui.checkbox(&mut self.filled, tr("Fill", "เติมสี")).on_hover_text(tr("Fill the inside of rectangles and ellipses", "ระบายสีข้างในสี่เหลี่ยมและวงรี"));
            });
        });
        group(ui, tr("Colors", "สี"), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().interact_size = vec2(40.0, 27.0);
                for (c, tip) in self.colors.iter_mut().zip([tr("Main color (left click)", "สีหลัก (คลิกซ้าย)"), tr("Second color (right click)", "สีที่สอง (คลิกขวา)")]) {
                    ui.color_edit_button_srgba_unmultiplied(c).on_hover_text(tip);
                }
            });
            if icon(ui, false, icons::ARROWS_LEFT_RIGHT, SMALL, tr("Swap colors  (X)", "สลับสี  (X)"), "").clicked() {
                self.colors.swap(0, 1);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 7.0);
                ui.add_space(2.0);
                for row in PALETTE.chunks(10) {
                    ui.horizontal(|ui| {
                        for hex in row {
                            let [_, r, g, b] = hex.to_be_bytes();
                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                            let edge = if resp.hovered() { (2.0, ACCENT) } else { (1.0, Color32::GRAY) };
                            ui.painter().circle(rect.center(), 9.5, Color32::from_rgb(r, g, b), edge);
                            if resp.clicked() { self.colors[0] = [r, g, b, 255] }
                            if resp.secondary_clicked() { self.colors[1] = [r, g, b, 255] }
                        }
                    });
                }
            });
        });
        group(ui, tr("Grid and Snap", "Grid และ Snap"), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                ui.horizontal(|ui| {
                    if icon(ui, self.grid_on, icons::GRID_FOUR, SMALL, tr("Show grid", "แสดง Grid"), "").clicked() {
                        self.grid_on = !self.grid_on;
                    }
                    let tip = tr("Snaps to the grid (if shown), the image's edges and center, and other layers\nHold Alt to turn it off for a moment", "ดูดเข้า Grid (ถ้าเปิด), ขอบและกึ่งกลางภาพ และเลเยอร์อื่น\nกด Alt ค้างไว้เพื่อปิดชั่วคราว");
                    if icon(ui, self.snap, icons::MAGNET, SMALL, "Snap", tip).clicked() {
                        self.snap = !self.snap;
                    }
                });
                ui.add_sized([58.0, 24.0], egui::DragValue::new(&mut self.grid).range(2.0..=512.0).fixed_decimals(0).suffix(" px"))
                    .on_hover_text(tr("Grid spacing (drag, or double-click to type)", "ระยะห่างของช่อง Grid (ลากหรือดับเบิลคลิกเพื่อพิมพ์)"));
            });
        });
        group(ui, tr("Layers", "เลเยอร์"), |ui| {
            if icon(ui, self.show_layers, icons::STACK, BIG, tr("Show layers panel", "แสดงแผงเลเยอร์"), "").clicked() {
                self.show_layers = !self.show_layers;
            }
        });
    }

    /// The upright sliders beside the canvas. Always the same width, so the picture never jumps.
    fn side_sliders(&mut self, ui: &mut Ui) {
        fn slider(ui: &mut Ui, on: bool, glyph: &str, name: &str, value: egui::Slider<'_>, shown: String) {
            ui.add_enabled_ui(on, |ui| {
                ui.label(egui::RichText::new(glyph).size(18.0)).on_hover_text(name);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - ui.spacing().interact_size.y) / 2.0);
                    ui.add(value.vertical().show_value(false)).on_hover_text(name);
                });
                ui.label(egui::RichText::new(shown).size(11.0));
                ui.add_space(8.0);
            });
        }
        use Tool::*;
        ui.spacing_mut().slider_width = ((ui.available_height() - 200.0) / 3.0).clamp(50.0, 150.0);
        ui.vertical_centered(|ui| {
            let tool = self.tool;
            if tool == Fill {
                let shown = self.tolerance.to_string();
                let name = tr("How similar a color must be to get filled", "ความใกล้เคียงสีที่จะเท");
                slider(ui, true, icons::PAINT_BUCKET, name, egui::Slider::new(&mut self.tolerance, 0..=255), shown);
            } else {
                let on = matches!(tool, Brush | Eraser | Line | Rect | Ellipse);
                let shown = format!("{:.0} px", self.size);
                let size = egui::Slider::new(&mut self.size, 1.0..=300.0).logarithmic(true).step_by(1.0);
                slider(ui, on, icons::PAINT_BRUSH_BROAD, tr("Size  ([ and ])", "ขนาด  ([ และ ])"), size, shown);
            }
            let on = matches!(tool, Brush | Eraser | Line | Rect | Ellipse | Fill);
            let shown = format!("{:.0}%", self.opacity * 100.0);
            slider(ui, on, icons::DROP_HALF, tr("Opacity", "ความทึบ"), egui::Slider::new(&mut self.opacity, 0.01..=1.0), shown);
            let shown = format!("{:.0}%", self.hardness * 100.0);
            let name = tr("Brush hardness", "ความคมของขอบแปรง");
            slider(ui, matches!(tool, Brush | Eraser), icons::FEATHER, name, egui::Slider::new(&mut self.hardness, 0.0..=1.0), shown);
        });
    }

    fn crop_to_selection(&mut self) {
        if let Some(area) = self.sel.take() {
            self.edit(|d| d.crop(area));
            self.fit_view = true;
        }
    }

    fn layer_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(SMALL);
            ui.strong(tr("Layers", "เลเยอร์"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon(ui, false, icons::PLUS, SMALL, tr("New layer", "เลเยอร์ใหม่"), "").clicked() { self.new_layer() }
            });
        });
        let before = self.doc.clone();
        let (n, active) = (self.doc.layers.len(), self.doc.active);
        let mut swap = None;
        ui.horizontal_wrapped(|ui| {
            let visible = active > 0 && before.layers[active].visible && before.layers[active - 1].visible;
            let act = |ui: &mut Ui, on: bool, glyph: &str, name: &str| {
                ui.add_enabled_ui(on, |ui| icon(ui, false, glyph, SMALL, name, "")).inner.clicked()
            };
            if act(ui, active + 1 < n, icons::ARROW_UP, tr("Move up", "เลื่อนขึ้น")) { swap = Some(active + 1) }
            if act(ui, active > 0, icons::ARROW_DOWN, tr("Move down", "เลื่อนลง")) { swap = Some(active - 1) }
            if act(ui, true, icons::COPY, tr("Duplicate", "ทำสำเนา")) { self.duplicate() }
            if act(ui, visible, icons::ARROW_LINE_DOWN, tr("Merge down", "รวมกับเลเยอร์ล่าง")) { self.edit(Doc::merge_down) }
            if act(ui, n > 1, icons::TRASH, tr("Delete layer  (Backspace)", "ลบเลเยอร์  (Backspace)")) { self.remove_layer() }
        });
        if let Some(to) = swap {
            self.edit(|d| {
                d.layers.swap(d.active, to);
                d.active = to;
            });
        }
        ui.separator();

        let before = self.doc.clone();
        let l = self.doc.layer();
        let name = ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            ui.label(tr("Opacity", "ความทึบ"));
            let mut percent = before.layers[before.active].opacity * 100.0;
            let slider = ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).fixed_decimals(0).suffix("%"));
            if slider.changed() {
                self.doc.layer().opacity = percent / 100.0;
            }
            self.commit_live(&slider, &before);
        });
        self.commit_live(&name, &before);
        ui.separator();

        let mut toggled = false;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for i in (0..self.doc.layers.len()).rev() {
                let l = &mut self.doc.layers[i];
                ui.push_id(l.id, |ui| ui.horizontal(|ui| {
                    ui.set_height(30.0);
                        let eye = if l.visible { icons::EYE } else { icons::EYE_SLASH };
                    if icon(ui, false, eye, SMALL, if l.visible { tr("Hide layer", "ซ่อนเลเยอร์") } else { tr("Show layer", "แสดงเลเยอร์") }, "").clicked() {
                        l.visible = !l.visible;
                        toggled = true;
                    }
                    let (thumb, _) = ui.allocate_exact_size(vec2(40.0, 30.0), Sense::hover());
                    ui.painter().rect_filled(thumb, 2.0, Color32::from_gray(200));
                    if let Some((_, tex)) = self.tex.get(&l.id) {
                        let size = tex.size_vec2();
                        let fitted = size * (thumb.size() / size).min_elem();
                        let at = Rect::from_center_size(thumb.center(), fitted);
                        ui.painter().image(tex.id(), at, UV, Color32::WHITE);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let glyph = if l.locked { icons::LOCK } else { icons::LOCK_OPEN };
                        if icon(ui, l.locked, glyph, SMALL, tr("Lock position", "ล็อกตำแหน่ง"), tr("You can still draw on it", "ยังวาดทับได้")).clicked() {
                            l.locked = !l.locked;
                            toggled = true;
                        }
                        let row = Button::selectable(i == self.doc.active, &l.name).shortcut_text("").truncate();
                        if ui.add_sized([ui.available_width(), 30.0], row).clicked() {
                            self.doc.active = i;
                        }
                    });
                }));
            }
        });
        if toggled {
            self.commit(before);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(24.0);
                        if let Some(p) = ui.ctx().pointer_latest_pos().filter(|p| self.view.contains(*p)) {
                let p = self.to_doc(p).floor();
                ui.label(format!("{}  {}, {}", icons::CROSSHAIR, p.x, p.y)).on_hover_text(tr("Mouse position", "ตำแหน่งเมาส์"));
                ui.separator();
            }
            let shown = match (&self.drag, self.sel) {
                (Some((Drag::Resize { to, .. } | Drag::Canvas { to, .. }, _)), _) => Some(*to),
                (_, Some(sel)) => Some(sel),
                _ if self.tool == Tool::Move => self.active_ink(),
                _ => None,
            };
            if let Some(r) = shown {
                let text = format!("{}  {} × {} px {} {}, {}", icons::SELECTION, r.width(), r.height(), tr("at", "ที่"), r.min.x, r.min.y);
                ui.label(text).on_hover_text(tr("Size and position of what is selected", "ขนาดและตำแหน่งของสิ่งที่เลือก"));
                ui.separator();
            }
            ui.label(format!("{}  {} × {} px", icons::FRAME_CORNERS, self.doc.w, self.doc.h)).on_hover_text(tr("Image size", "ขนาดภาพ"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.update_button(ui);
                if icon(ui, false, icons::CORNERS_OUT, 22.0, tr("Fit to window", "พอดีหน้าต่าง"), "").clicked() { self.fit_view = true }
                let mut percent = self.zoom * 100.0;
                let slider = egui::Slider::new(&mut percent, 2.0..=6400.0).logarithmic(true).fixed_decimals(0).suffix("%");
                if ui.add(slider).changed() {
                    self.zoom_around(self.view.center(), percent / 100.0 / self.zoom);
                }
                ui.add(egui::Label::new(egui::RichText::new(&self.hint).weak()).truncate());
            });
        });
    }

    fn size_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.dialog else { return };
        let (mut ok, mut close) = (false, false);
        // A picture may have been copied in another app meanwhile.
        if d.new && ctx.input(|i| i.events.contains(&Event::WindowFocused(true))) {
            d.clip = clip_size();
        }
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(20.0);
        let modal = egui::Modal::new("size".into()).frame(frame).show(ctx, |ui| {
            ui.spacing_mut().interact_size.y = SMALL;
            ui.heading(if d.new { tr("New image", "ภาพใหม่") } else { tr("Resize image", "ปรับขนาดภาพ") });
            ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                if d.new {
                    ui.vertical(|ui| {
                        ui.set_width(250.0);
                        ui.spacing_mut().interact_size.y = 26.0;
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ok |= d.sizes(ui);
                    });
                    ui.add_space(16.0);
                }
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    if d.new {
                        d.preview(ui);
                        ui.add_space(8.0);
                    }
                    egui::Grid::new("size").num_columns(2).min_col_width(56.0).show(ui, |ui| {
                        for (label, v) in [(tr("Width", "กว้าง"), &mut d.w), (tr("Height", "สูง"), &mut d.h)] {
                            ui.label(label);
                            ui.add_sized([136.0, SMALL], egui::DragValue::new(v).range(1..=MAX_SIDE).suffix(" px"));
                            ui.end_row();
                        }
                    });
                    if d.new {
                        ui.add_space(4.0);
                        ui.add_enabled_ui(d.w != d.h, |ui| ui.horizontal(|ui| {
                            for (name, on) in [(tr("Portrait", "แนวตั้ง"), d.h > d.w), (tr("Landscape", "แนวนอน"), d.w > d.h)] {
                                if ui.add(Button::selectable(on, name).frame_when_inactive(true).min_size(vec2(96.0, SMALL))).clicked() && !on {
                                    std::mem::swap(&mut d.w, &mut d.h);
                                }
                            }
                        }));
                    } else {
                        ui.checkbox(&mut d.scale, tr("Scale the content too", "ย่อ/ขยายเนื้อหาตามไปด้วย"));
                    }
                });
            });
            ui.add_space(16.0);
            let row = vec2(ui.min_rect().width(), 32.0);
            ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = if d.new { tr("Create", "สร้าง") } else { tr("Resize", "ปรับขนาด") };
                let main = ui.visuals().selection;
                let name = egui::RichText::new(name).color(main.stroke.color);
                ok |= ui.add(Button::new(name).fill(main.bg_fill).min_size(vec2(96.0, 32.0))).clicked();
                close = ui.add(Button::new(tr("Cancel", "ยกเลิก")).min_size(vec2(80.0, 32.0))).clicked();
            });
        });
        ok |= ctx.input(|i| i.key_pressed(Key::Enter));
        if ok {
            let (w, h, new, scale) = (d.w, d.h, d.new, d.scale);
            if new {
                self.replace_doc(paper(w, h), None);
            } else if scale {
                self.edit(|d| d.scale(w, h));
            } else {
                self.edit(|d| d.reframe(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))));
            }
            self.sel = None;
            self.fit_view = true;
        }
        if ok || close || modal.should_close() {
            self.dialog = None;
        }
    }

    fn text_window(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.typing else { return };
        let (mut done, mut cancel) = (false, false);
        egui::Window::new(tr("Type text", "พิมพ์ข้อความ"))
            .collapsible(false)
            .resizable(false)
            .default_pos(self.view.center_bottom() - vec2(160.0, 190.0))
            .show(ctx, |ui| {
                let edit = ui.add(egui::TextEdit::multiline(&mut t.text).desired_rows(3).desired_width(320.0));
                // Letting go of the click that opened this counts as clicking elsewhere
                // and drops the focus, so keep asking until the mouse is up.
                if !t.focused {
                    edit.request_focus();
                    t.focused = ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) && edit.has_focus();
                    ui.ctx().request_repaint();
                }
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("family").selected_text(&self.family).width(200.0).show_ui(ui, |ui| {
                        for f in &self.text.families {
                            ui.selectable_value(&mut self.family, f.clone(), f);
                        }
                    });
                    ui.add(egui::DragValue::new(&mut self.font_size).range(4.0..=1000.0).suffix(" px"));
                });
                ui.horizontal(|ui| {
                    done = ui.button(tr("Done", "เสร็จ")).clicked();
                    cancel = ui.button(tr("Cancel", "ยกเลิก")).clicked();
                });
            });
        let now = (t.text.clone(), self.family.clone(), self.font_size, self.colors[0]);
        if t.shown.as_ref() != Some(&now) {
            let drawn = self.text.render(&now.0, &now.1, now.2, Rgba(now.3));
            let (img, offset) = drawn.unwrap_or((RgbaImage::new(1, 1), Pos2::ZERO));
            self.doc.layers[self.doc.active].set(img, t.at + offset.to_vec2());
            t.shown = Some(now);
        }
        if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.cancel();
        } else if done {
            self.finish_text();
        }
    }

    fn sync_textures(&mut self, ctx: &egui::Context) {
        let options = TextureOptions { magnification: egui::TextureFilter::Nearest, ..TextureOptions::LINEAR };
        let to_color = |img: &RgbaImage| {
            ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
        };
        let painted = self.painted.take();
        for l in &self.doc.layers {
            match self.tex.get_mut(&l.id) {
                Some((rev, _)) if *rev == l.rev => continue,
                Some((rev, tex)) if tex.size_vec2() == size_of(&l.img) => {
                    match painted {
                        Some((id, from, r)) if id == l.id && from == *rev => {
                            if r.is_positive() {
                                let at = r.min - l.pos;
                                tex.set_partial([at.x as usize, at.y as usize], to_color(&l.crop(r)), options);
                            }
                        }
                        _ => tex.set(to_color(&l.img), options),
                    }
                    *rev = l.rev;
                }
                _ => {
                    let tex = ctx.load_texture(&l.name, to_color(&l.img), options);
                    self.tex.insert(l.id, (l.rev, tex));
                }
            }
            ctx.request_repaint();
        }
        self.tex.retain(|id, _| self.doc.layers.iter().any(|l| l.id == *id));
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.view = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(self.view, Sense::drag());
        let size = self.doc.canvas().size();
        if std::mem::take(&mut self.fit_view) {
            self.zoom = ((self.view.size() - Vec2::splat(48.0)) / size).min_elem().clamp(0.02, 8.0);
            self.origin = self.view.center() - size * self.zoom / 2.0;
        }

        let (space, mods, zoom, scroll) =
            ctx.input(|i| (i.key_down(Key::Space), i.modifiers, i.zoom_delta(), i.smooth_scroll_delta()));
        if let Some(p) = resp.hover_pos().filter(|_| self.drag.is_none()) {
            if zoom != 1.0 { self.zoom_around(p, zoom) } else { self.origin += scroll }
        }
        if self.drag.is_none() && resp.dragged() && (space || resp.dragged_by(PointerButton::Middle)) {
            self.origin += resp.drag_delta();
        }
        let (left, right) = (PointerButton::Primary, PointerButton::Secondary);
        if let Some(p) = resp.interact_pointer_pos() {
            if !space && self.drag.is_none() && (resp.drag_started_by(left) || resp.drag_started_by(right)) {
                if self.typing.is_some() {
                    self.finish_text();
                } else if mods.command {
                    self.pick_layer(self.to_doc(p));
                } else {
                    self.press(self.to_doc(p), resp.drag_started_by(right), mods.alt);
                }
            }
            if self.drag.is_some() {
                // Every reported position, not just the last, keeps fast curves round.
                let mut path: Vec<_> = ctx.input(|i| {
                    let moves = i.events.iter().filter_map(|e| match e {
                        Event::PointerMoved(p) => Some(self.to_doc(*p)),
                        _ => None,
                    });
                    if resp.drag_started() { vec![] } else { moves.collect() }
                });
                path.push(self.to_doc(p));
                self.drag_to(&path, mods.shift, mods.alt);
            }
        }
        if self.drag.is_some() && !resp.dragged() {
            self.release();
        }

        self.sync_textures(&ctx);
        self.draw(ui);

        if let Some(p) = resp.hover_pos() {
            let knob = match &self.drag {
                Some((Drag::Canvas { way, .. }, _)) => Some(*way),
                Some(_) => None,
                None => self.canvas_knob_at(self.to_doc(p)),
            };
            let brush = matches!(self.tool, Tool::Brush | Tool::Eraser) && knob.is_none();
            let icon = if space {
                CursorIcon::Grab
            } else if mods.command && self.drag.is_none() {
                CursorIcon::PointingHand
            } else if let Some(way) = knob {
                match way.x * way.y {
                    0.0 if way.x == 0.0 => CursorIcon::ResizeVertical,
                    0.0 => CursorIcon::ResizeHorizontal,
                    d if d > 0.0 => CursorIcon::ResizeNwSe,
                    _ => CursorIcon::ResizeNeSw,
                }
            } else if self.tool == Tool::Move {
                let at = self.to_doc(p);
                match self.handle_at(at) {
                    Some((c, a)) if (c.x > a.x) == (c.y > a.y) => CursorIcon::ResizeNwSe,
                    Some(_) => CursorIcon::ResizeNeSw,
                    None if self.layer_at(at).is_some() => CursorIcon::Move,
                    None => CursorIcon::Default,
                }
            } else {
                CursorIcon::Crosshair
            };
            ctx.set_cursor_icon(icon);
            if brush && !space {
                let r = (self.size * self.zoom / 2.0).max(2.0);
                let painter = ui.painter_at(self.view);
                painter.circle_stroke(p, r, (1.0, Color32::BLACK));
                painter.circle_stroke(p, r + 1.0, (1.0, Color32::WHITE));
            }
        }
        if !self.dropped.is_empty() || ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_stroke(self.view.shrink(3.0), 6.0, (4.0, ACCENT), StrokeKind::Inside);
        }
    }

    fn draw(&mut self, ui: &Ui) {
        let painter = ui.painter_at(self.view);
        let dark = ui.visuals().dark_mode;
        painter.rect_filled(self.view, 0.0, Color32::from_gray(if dark { 40 } else { 190 }));
        let paper = self.to_screen(self.doc.canvas());
        let inside = painter.with_clip_rect(paper);

        let checker = self.checker.get_or_insert_with(|| {
            let (a, b) = (Color32::from_gray(255), Color32::from_gray(215));
            ui.ctx().load_texture("checker", ColorImage::new([2, 2], vec![a, b, b, a]), TextureOptions::NEAREST_REPEAT)
        });
        inside.image(checker.id(), paper, Rect::from_min_size(Pos2::ZERO, paper.size() / 16.0), Color32::WHITE);

        for (i, l) in self.doc.layers.iter().enumerate().filter(|(_, l)| l.visible) {
            let Some((_, tex)) = self.tex.get(&l.id) else { continue };
            let (id, tint): (TextureId, _) = (tex.id(), Color32::WHITE.gamma_multiply(l.opacity));
            let (rect, uv) = match &self.drag {
                // While resizing only the preview is stretched; pixels change on release.
                Some((Drag::Resize { ink, to, .. }, _)) if i == self.doc.active => {
                    let (r, s) = (l.rect(), l.rect().size());
                    (*to, Rect::from_min_max(((ink.min - r.min) / s).to_pos2(), ((ink.max - r.min) / s).to_pos2()))
                }
                _ => (l.rect(), UV),
            };
            inside.image(id, self.to_screen(rect), uv, tint);
        }

        let seen = paper.intersect(self.view);
        let step = self.grid * self.zoom;
        if self.grid_on && step >= 4.0 && seen.is_positive() {
            let line = (1.0, Color32::from_rgba_unmultiplied(0, 120, 215, 90));
            let mut n = ((seen.min.x - paper.min.x) / step).ceil();
            while paper.min.x + n * step <= seen.max.x {
                inside.vline(paper.min.x + n * step, seen.y_range(), line);
                n += 1.0;
            }
            let mut n = ((seen.min.y - paper.min.y) / step).ceil();
            while paper.min.y + n * step <= seen.max.y {
                inside.hline(seen.x_range(), paper.min.y + n * step, line);
                n += 1.0;
            }
        }
        painter.rect_stroke(paper, 0.0, (1.0, Color32::from_gray(110)), StrokeKind::Outside);
        if let Some((Drag::Canvas { to, .. }, _)) = &self.drag {
            let r = self.to_screen(*to);
            painter.rect_stroke(r, 0.0, (1.0, Color32::WHITE), StrokeKind::Middle);
            let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            painter.extend(Shape::dashed_line(&corners, (1.0, Color32::BLACK), 5.0, 5.0));
        }
        for (c, _) in self.canvas_knobs() {
            let knob = Rect::from_center_size(self.origin + c.to_vec2() * self.zoom, Vec2::splat(7.0));
            painter.rect(knob, 0.0, Color32::WHITE, (1.0, Color32::from_gray(70)), StrokeKind::Inside);
        }
        if self.mirror && matches!(self.tool, Tool::Brush | Tool::Eraser) {
            let x = paper.center().x;
            painter.extend(Shape::dashed_line(&[pos2(x, paper.min.y), pos2(x, paper.max.y)], (1.0, GUIDE), 6.0, 4.0));
        }

        let frame = match &self.drag {
            Some((Drag::Resize { to, .. }, _)) => Some(*to),
            // Also while selecting, where a click picks the layer and Backspace deletes it.
            _ if self.sel.is_none() && self.tool == Tool::Select && self.drag.is_none() || self.tool == Tool::Move => {
                self.active_ink().filter(|_| self.doc.layer().visible)
            }
            _ => None,
        };
        if let Some(r) = frame.map(|r| self.to_screen(r)) {
            painter.rect_stroke(r, 0.0, (1.0, ACCENT), StrokeKind::Outside);
            if self.tool == Tool::Move && !self.doc.layer().locked {
                for (c, _) in Self::handles(r) {
                    let knob = Rect::from_center_size(c, Vec2::splat(9.0));
                    painter.rect_filled(knob, 1.0, Color32::WHITE);
                    painter.rect_stroke(knob, 1.0, (1.5, ACCENT), StrokeKind::Inside);
                }
            }
        }
        if let Some(r) = self.sel.map(|r| self.to_screen(r)) {
            painter.rect_stroke(r, 0.0, (1.0, Color32::WHITE), StrokeKind::Middle);
            let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            painter.extend(Shape::dashed_line(&corners, (1.0, Color32::BLACK), 5.0, 5.0));
        }
        if let Some(x) = self.guides[0] {
            painter.vline(self.origin.x + x * self.zoom, self.view.y_range(), (1.0, GUIDE));
        }
        if let Some(y) = self.guides[1] {
            painter.hline(self.view.x_range(), self.origin.y + y * self.zoom, (1.0, GUIDE));
        }
    }
}

/// What an Edit menu pick means to the text box being typed in. None: not a text command.
#[cfg(target_os = "macos")]
fn for_text(action: Action, clipboard: impl FnOnce() -> Option<String>) -> Option<Event> {
    Some(match action {
        Action::Cut => Event::Cut,
        Action::Copy => Event::Copy,
        Action::Paste => Event::Paste(clipboard().unwrap_or_default()),
        Action::Undo | Action::Redo | Action::SelectAll => {
            let keys = menu::items().find(|i| i.0 == action)?.2?;
            Event::Key { key: keys.logical_key, physical_key: None, pressed: true, repeat: false, modifiers: keys.modifiers }
        }
        _ => return None,
    })
}

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.lang_picked {
            storage.set_string("lang", if lang::thai() { "th" } else { "en" }.into());
        }
        storage.set_string("auto_update", self.updates.auto.to_string());
    }

    fn on_exit(&mut self) {
        self.updates.finish();
    }

    /// Only the choices made in the menus are remembered between runs.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // The menu bar takes Cmd+C and friends before the window sees them,
        // so a text box in use has to be handed them back.
        let typing = ctx.egui_wants_keyboard_input();
        let clipboard = || arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok();
        for action in self.menu.as_ref().map(|m| m.clicked()).unwrap_or_default() {
            match for_text(action, clipboard).filter(|_| typing) {
                Some(event) => input.events.push(event),
                None => self.asked.push(action),
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && !self.may_discard() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.updates.restart = false;
        }
        self.take_news();
        self.take_drops(&ctx);
        let busy = self.typing.is_some() || self.dialog.is_some() || self.filling.is_some();
        let keys = !busy && !ctx.egui_wants_keyboard_input();
        self.nudge(&ctx, keys);
        if keys {
            self.shortcuts(&ctx);
        }

        for action in std::mem::take(&mut self.asked) {
            if action == Action::Quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.state_of(action).0 {
                self.act(action);
            }
        }
        let busy = self.typing.is_some() || self.dialog.is_some() || self.filling.is_some();

        if self.menu_in_window() {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        }
        egui::Panel::top("ribbon").show(ui, |ui| {
            // In a narrow window: a thin grey bar below the group names, not a black one over them.
            ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: 4.0, ..egui::style::ScrollStyle::thin() };
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| self.ribbon(ui, busy));
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("sliders").resizable(false).exact_size(58.0).show(ui, |ui| {
            ui.add_space(8.0);
            self.side_sliders(ui);
        });
        if self.show_layers {
            egui::Panel::right("layers").default_size(250.0).min_size(210.0).show(ui, |ui| {
                if busy { ui.disable() }
                ui.add_space(4.0);
                self.layer_panel(ui);
            });
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas(ui));
        self.text_window(&ctx);
        self.size_dialog(&ctx);
        self.filling_window(&ctx);
        self.help_window(&ctx);
        #[cfg(target_os = "macos")]
        if let Some(mut menu) = self.menu.take() {
            if menu.thai != lang::thai()
                && let Ok(new) = menu::native::MenuBar::new(ctx.clone())
            {
                menu = new;
            }
            let typing = ctx.egui_wants_keyboard_input();
            menu.refresh(|a| {
                let (on, ticked) = self.state_of(a);
                (on || typing && for_text(a, || None).is_some(), ticked)
            });
            self.menu = Some(menu);
        }

        let name = self.path.as_deref().map_or(tr("Untitled", "ภาพใหม่").into(), stem);
        let mark = if self.unsaved { "• " } else { "" };
        let title = format!("{mark}{name} — RSPaint");
        if ctx.input(|i| i.viewport().title.as_ref() != Some(&title)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

fn main() -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]).with_min_inner_size([820.0, 520.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("bundled icon")),
        persist_window: false,
        ..Default::default()
    };
    // We bring our own menu bar.
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|b| {
            b.with_default_menu(false);
        }));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = &mut options;

    eframe::run_native(
        "RSPaint",
        options,
        Box::new(|cc| {
            let picked = cc.storage.and_then(|s| s.get_string("lang"));
            lang::set_thai(lang::starts_thai(picked.as_deref(), sys_locale::get_locale().as_deref()));
            let mut app = App::new();
            app.alert = app.alert.set_parent(cc);
            app.updates = Updates::new(cc.egui_ctx.clone());
            app.updates.auto = cc.storage.and_then(|s| s.get_string("auto_update")).as_deref() != Some("false");
            app.updates.check(false);
            cc.egui_ctx.set_fonts(app.text.ui_fonts());
            // Cmd +/- should not blow up the menus.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            #[cfg(target_os = "macos")]
            {
                app.menu = Some(menu::native::MenuBar::new(cc.egui_ctx.clone())?);
            }
            if let Some(path) = std::env::args_os().nth(1) {
                app.open(path.into());
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut a = App::new();
        a.replace_doc(paper(200, 100), None);
        a
    }

    fn drag(a: &mut App, tool: Tool, from: (f32, f32), to: (f32, f32)) {
        a.tool = tool;
        a.press(pos2(from.0, from.1), false, false);
        a.drag_to(&[pos2(from.0, from.1)], false, false);
        a.drag_to(&[pos2(to.0, to.1)], false, false);
        a.release();
    }

    fn seen(a: &App) -> RgbaImage {
        flatten(&a.doc.layers, a.doc.canvas())
    }

    #[test]
    fn drawing_undo_and_redo() {
        let mut a = app();
        let blank = seen(&a);
        drag(&mut a, Tool::Brush, (20.0, 50.0), (100.0, 50.0));
        let drawn = seen(&a);
        assert_eq!(drawn.get_pixel(60, 50).0, [0, 0, 0, 255]);
        assert_eq!(drawn.get_pixel(60, 60).0, [255; 4]);
        a.step(true);
        assert_eq!(seen(&a), blank);
        a.step(false);
        assert_eq!(seen(&a), drawn);
    }

    #[test]
    fn mirror_draws_both_sides() {
        let mut a = app();
        a.mirror = true;
        drag(&mut a, Tool::Brush, (20.0, 50.0), (40.0, 30.0));
        let img = seen(&a);
        assert_eq!(img, imageops::flip_horizontal(&img));
        assert_eq!(img.get_pixel(20, 50).0[0], 0);
    }

    #[test]
    fn dropped_picture_snaps_to_centre_grid_and_neighbours() {
        let mut a = app();
        let blue = RgbaImage::from_pixel(40, 20, Rgba([0, 0, 255, 255]));
        // Slightly off centre: lands exactly in the middle.
        a.place(blue.clone(), "a".into(), pos2(103.0, 47.0));
        assert_eq!(a.doc.layer().pos, pos2(80.0, 40.0));
        // Dragged near the left edge: its side sticks to it.
        drag(&mut a, Tool::Move, (100.0, 50.0), (25.0, 50.0));
        assert_eq!(a.doc.layer().pos, pos2(0.0, 40.0));
        // A second one sticks to the first one's right side.
        a.place(blue, "b".into(), pos2(150.0, 50.0));
        drag(&mut a, Tool::Move, (150.0, 50.0), (64.0, 50.0));
        assert_eq!(a.doc.layer().pos, pos2(40.0, 40.0));
        // The grid takes over where no object line is near, and Snap off means free.
        (a.grid_on, a.grid) = (true, 16.0);
        drag(&mut a, Tool::Move, (60.0, 50.0), (86.0, 76.0));
        assert_eq!(a.doc.layer().pos.y, 64.0);
        a.snap = false;
        drag(&mut a, Tool::Move, (90.0, 75.0), (91.0, 76.0));
        assert_eq!(a.doc.layer().pos.y, 65.0);
    }

    #[test]
    fn corner_drag_keeps_proportions_and_locked_layers_stay() {
        let mut a = app();
        a.snap = false;
        a.place(RgbaImage::from_pixel(40, 20, Rgba([0, 0, 255, 255])), "a".into(), pos2(30.0, 20.0));
        drag(&mut a, Tool::Move, (50.0, 30.0), (90.0, 35.0));
        assert_eq!(a.active_ink(), Some(Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 40.0))));
        a.doc.layer().locked = true;
        let before = seen(&a);
        drag(&mut a, Tool::Move, (50.0, 30.0), (120.0, 60.0));
        assert_eq!(seen(&a), before);
    }

    #[test]
    fn selection_drag_moves_pixels_and_undoes_in_one_step() {
        let mut a = app();
        a.snap = false;
        a.filled = true;
        drag(&mut a, Tool::Rect, (10.0, 10.0), (30.0, 30.0));
        let before = seen(&a);
        drag(&mut a, Tool::Select, (10.0, 10.0), (30.0, 30.0));
        assert_eq!(a.sel, Some(Rect::from_min_max(pos2(10.0, 10.0), pos2(30.0, 30.0))));
        drag(&mut a, Tool::Select, (20.0, 20.0), (120.0, 60.0));
        let img = seen(&a);
        assert_eq!((img.get_pixel(20, 20).0, img.get_pixel(120, 60).0), ([255; 4], [0, 0, 0, 255]));
        a.step(true);
        assert_eq!(seen(&a), before);
    }

    #[test]
    fn backspace_deletes_the_picture_with_any_tool() {
        let mut a = app();
        a.snap = false;
        let blank = seen(&a);
        let blue = RgbaImage::from_pixel(40, 20, Rgba([0, 0, 255, 255]));
        let ctx = egui::Context::default();
        let press = |a: &mut App, pressed: bool| {
            let key = Event::Key { key: Key::Backspace, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
            let _ = ctx.run_ui(egui::RawInput { events: vec![key], ..Default::default() }, |ui| a.shortcuts(ui.ctx()));
        };
        for tool in [Tool::Move, Tool::Select, Tool::Brush] {
            a.place(blue.clone(), "a".into(), pos2(100.0, 50.0));
            a.tool = tool;
            press(&mut a, true);
            press(&mut a, true);
            press(&mut a, false);
            assert_eq!((seen(&a), a.doc.layers.len()), (blank.clone(), 2), "one press, one picture");
        }
        a.step(true);
        assert_eq!(a.doc.layers.len(), 3);

        // Clicking a picture drops an old selection, so all of the picture goes.
        a.sel = Some(Rect::from_min_max(pos2(90.0, 45.0), pos2(95.0, 50.0)));
        drag(&mut a, Tool::Move, (100.0, 50.0), (100.0, 50.0));
        press(&mut a, true);
        assert_eq!((seen(&a), a.doc.layers.len()), (blank, 2));

        // The last layer cannot go, but its picture can.
        a.replace_doc(Doc::new(blue), None);
        a.erase();
        assert!(seen(&a).pixels().all(|p| p[3] == 0));
        a.step(true);
        assert_eq!(seen(&a).get_pixel(5, 5).0, [0, 0, 255, 255]);
    }

    #[test]
    fn deleting_shows_white_until_the_background_goes_too() {
        let path = std::env::temp_dir().join(format!("rspaint-open-{}.png", std::process::id()));
        let area = Some(Rect::from_min_max(pos2(5.0, 5.0), pos2(15.0, 15.0)));
        let open = |a: &mut App, color| {
            RgbaImage::from_pixel(40, 30, Rgba(color)).save(&path).unwrap();
            a.open(path.clone());
            a.sel = area;
            a.erase();
        };
        let mut a = app();
        open(&mut a, [255, 0, 0, 255]);
        assert_eq!((seen(&a).get_pixel(10, 10).0, seen(&a).get_pixel(30, 10).0), ([255; 4], [255, 0, 0, 255]));
        a.doc.active = 0;
        a.remove_layer();
        assert_eq!((seen(&a).get_pixel(10, 10).0[3], seen(&a).get_pixel(30, 10).0), (0, [255, 0, 0, 255]));
        // A see-through picture stays that way.
        open(&mut a, [255, 0, 0, 100]);
        assert_eq!((a.doc.layers.len(), seen(&a).get_pixel(10, 10).0[3], seen(&a).get_pixel(30, 10).0[3]), (1, 0, 100));
        std::fs::remove_file(&path).unwrap();

        // The same goes for a new image.
        let mut a = app();
        a.filled = true;
        drag(&mut a, Tool::Rect, (0.0, 0.0), (50.0, 50.0));
        a.sel = area;
        a.erase();
        assert_eq!(seen(&a).get_pixel(10, 10).0, [255; 4]);
        a.doc.active = 0;
        a.erase();
        assert_eq!((seen(&a).get_pixel(10, 10).0[3], seen(&a).get_pixel(100, 80).0), (0, [255; 4]));
    }

    #[test]
    fn deleting_blends_in_or_changes_nothing() {
        let mut a = app();
        a.snap = false;
        a.filled = true;
        let blank = seen(&a);
        drag(&mut a, Tool::Rect, (90.0, 40.0), (110.0, 60.0));
        let drawn = seen(&a);
        a.sel = Some(Rect::from_min_max(pos2(85.0, 35.0), pos2(115.0, 65.0)));
        a.delete(Erase::Blend);
        assert_eq!(seen(&a), blank);
        a.step(true);
        assert_eq!(seen(&a), drawn);

        let steps = a.undo.len();
        a.select_all();
        a.delete(Erase::Blend);
        assert_eq!((seen(&a), a.undo.len()), (drawn, steps));
    }

    #[test]
    fn a_slow_deletion_changes_nothing_until_it_is_done() {
        let mut a = app();
        a.snap = false;
        a.filled = true;
        let blank = seen(&a);
        drag(&mut a, Tool::Rect, (90.0, 40.0), (110.0, 60.0));
        let (drawn, steps) = (seen(&a), a.undo.len());
        let area = Rect::from_min_max(pos2(85.0, 35.0), pos2(115.0, 65.0));
        a.sel = Some(area);
        a.start_fill(Erase::Blend, area);
        assert!(!a.state_of(Action::Undo).0, "nothing else meanwhile");
        a.cancel_fill();
        assert!(!a.finish_fill(QUICK));
        assert_eq!((seen(&a), a.undo.len()), (drawn, steps));
        assert!(a.state_of(Action::Undo).0);

        a.start_fill(Erase::Blend, area);
        assert!(a.finish_fill(QUICK));
        assert_eq!((seen(&a), a.undo.len()), (blank, steps + 1));
    }

    #[test]
    fn a_deletion_follows_the_settings_until_something_else_happens() {
        let mut a = app();
        a.snap = false;
        a.filled = true;
        let blank = seen(&a);
        drag(&mut a, Tool::Rect, (90.0, 40.0), (110.0, 60.0));
        let (drawn, steps) = (seen(&a), a.undo.len());
        let area = Rect::from_min_max(pos2(85.0, 35.0), pos2(115.0, 65.0));
        let direct = |erase, feather| {
            let mut d = app();
            d.replace_doc(a.doc.clone(), None);
            (d.sel, d.feather) = (Some(area), feather);
            d.delete(erase);
            seen(&d)
        };
        let wanted = [(Erase::Soft, 4.0), (Erase::Soft, 12.0), (Erase::Blend, 12.0), (Erase::Clear, 12.0), (Erase::Blend, 12.0)].map(|(e, f)| (e, f, direct(e, f)));
        a.sel = Some(area);
        a.redo_erase();
        assert_eq!(seen(&a), drawn, "nothing was deleted yet");
        a.erase();
        for (erase, feather, wanted) in wanted {
            (a.erase, a.feather) = (erase, feather);
            a.redo_erase();
            assert_eq!(seen(&a), wanted);
            assert_eq!(a.undo.len(), steps + 1, "still one step");
        }
        assert_eq!(seen(&a), blank);
        a.step(true);
        assert_eq!(seen(&a), drawn);
        a.sel = Some(area);
        a.redo_erase();
        assert_eq!(seen(&a), drawn, "undone, so it stays undone");

        // A way that finds nothing to do puts the picture back, and the next one works again.
        a.select_all();
        (a.erase, a.feather) = (Erase::Clear, 12.0);
        a.erase();
        a.erase = Erase::Blend;
        a.redo_erase();
        assert_eq!((seen(&a), a.undo.len()), (drawn.clone(), steps));
        a.erase = Erase::Clear;
        a.redo_erase();
        assert_eq!(a.undo.len(), steps + 1);
        assert_eq!(seen(&a), blank);

        // Painting afterwards ends it.
        a.sel = Some(area);
        a.erase();
        drag(&mut a, Tool::Brush, (20.0, 20.0), (60.0, 20.0));
        let painted = seen(&a);
        (a.sel, a.erase) = (Some(area), Erase::Soft);
        a.redo_erase();
        assert_eq!(seen(&a), painted);
    }

    #[test]
    fn dragging_a_knob_moves_that_side_of_the_canvas() {
        let mut a = app();
        (a.snap, a.origin) = (false, pos2(50.0, 50.0));
        drag(&mut a, Tool::Brush, (20.0, 50.0), (100.0, 50.0));
        let steps = a.undo.len();
        // Right edge, with a painting tool: only the width changes, and the new part is white.
        drag(&mut a, Tool::Brush, (209.0, 50.0), (260.0, 90.0));
        assert_eq!((a.doc.w, a.doc.h, a.undo.len()), (260, 100, steps + 1));
        assert_eq!((seen(&a).get_pixel(250, 50).0, seen(&a).get_pixel(60, 50).0), ([255; 4], [0, 0, 0, 255]));
        assert_eq!(a.origin, pos2(50.0, 50.0));
        // Top left corner: the picture stays where it is on the screen.
        drag(&mut a, Tool::Brush, (-9.0, -9.0), (-30.0, -20.0));
        assert_eq!((a.doc.w, a.doc.h, a.origin), (290, 120, pos2(20.0, 30.0)));
        assert_eq!((seen(&a).get_pixel(0, 0).0, seen(&a).get_pixel(90, 70).0), ([255; 4], [0, 0, 0, 255]));
        // Never past the other side nor larger than a texture can be.
        drag(&mut a, Tool::Brush, (299.0, 129.0), (-500.0, 99_999.0));
        assert_eq!((a.doc.w, a.doc.h), (1, MAX_SIDE));
        for _ in 0..3 { a.step(true) }
        assert_eq!((a.doc.w, a.doc.h, a.undo.len()), (200, 100, steps));

        // Just clicking one changes nothing, and Escape puts the edge back.
        drag(&mut a, Tool::Brush, (209.0, 50.0), (200.0, 50.0));
        assert_eq!(a.undo.len(), steps);
        a.press(pos2(209.0, 50.0), false, false);
        a.drag_to(&[pos2(300.0, 50.0)], false, false);
        a.cancel();
        a.release();
        assert_eq!((a.doc.w, a.undo.len()), (200, steps));
    }

    #[test]
    fn pasting_a_larger_picture_grows_the_canvas_in_one_step() {
        let red = |w, h| RgbaImage::from_pixel(w, h, Rgba([255, 0, 0, 255]));
        let mut a = app();
        a.paste_picture(red(300, 60));
        assert_eq!((a.doc.w, a.doc.h, a.doc.layer().pos, a.undo.len()), (300, 100, Pos2::ZERO, 1));
        assert_eq!((seen(&a).get_pixel(299, 59).0, seen(&a).get_pixel(299, 99).0), ([255, 0, 0, 255], [255; 4]));
        a.step(true);
        assert_eq!((a.doc.w, a.doc.h, a.doc.layers.len()), (200, 100, 2));
        // One that fits leaves the canvas alone, and there is a largest size.
        a.paste_picture(red(200, 100));
        assert_eq!((a.doc.w, a.doc.h), (200, 100));
        a.paste_picture(red(MAX_SIDE + 100, 10));
        assert_eq!((a.doc.w, a.doc.h, size_of(&a.doc.layer().img).x), (MAX_SIDE, 100, MAX_SIDE as f32));
    }

    #[test]
    fn clicking_a_picture_selects_its_layer() {
        let mut a = app();
        a.snap = false;
        let blue = RgbaImage::from_pixel(40, 20, Rgba([0, 0, 255, 255]));
        a.place(blue.clone(), "low".into(), pos2(50.0, 50.0));
        a.place(blue, "high".into(), pos2(70.0, 50.0));
        a.doc.layers[2].locked = true;
        let (steps, before) = (a.undo.len(), seen(&a));
        let click = |a: &mut App, x: f32| {
            drag(a, Tool::Select, (x, 50.0), (x, 50.0));
            a.doc.active
        };
        assert_eq!((click(&mut a, 35.0), click(&mut a, 85.0)), (2, 3), "a locked one too");
        assert_eq!((click(&mut a, 60.0), click(&mut a, 60.0), click(&mut a, 60.0)), (2, 3, 2), "one after the other");
        assert_eq!(click(&mut a, 150.0), 2, "nothing there but the background");
        assert_eq!((a.undo.len(), a.sel), (steps, None));

        // Dragging still selects a part, and the click that lets go of it picks nothing.
        drag(&mut a, Tool::Select, (75.0, 45.0), (85.0, 55.0));
        assert!(a.sel.is_some() && a.doc.active == 2);
        assert_eq!((click(&mut a, 60.0), a.sel), (2, None));

        // The move tool picks a locked picture as well, without moving it.
        drag(&mut a, Tool::Move, (35.0, 50.0), (100.0, 80.0));
        a.doc.active = 3;
        drag(&mut a, Tool::Move, (35.0, 50.0), (100.0, 80.0));
        assert_eq!((a.doc.active, seen(&a)), (2, before.clone()));

        // With Cmd or Ctrl held a painting tool does so too, instead of painting.
        (a.tool, a.fit_view, a.zoom, a.origin) = (Tool::Brush, false, 1.0, pos2(20.0, 20.0));
        let ctx = egui::Context::default();
        let mut mouse = |pressed: Option<bool>| {
            let (pos, modifiers) = (pos2(105.0, 70.0), Modifiers::COMMAND);
            let event = pressed.map_or(Event::PointerMoved(pos), |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)));
            let _ = ctx.run_ui(egui::RawInput { events: vec![event], modifiers, screen_rect, ..Default::default() }, |ui| a.canvas(ui));
        };
        for event in [None, None, Some(true), Some(false)] { mouse(event) }
        assert_eq!((a.doc.active, a.undo.len(), seen(&a)), (3, steps, before));
    }

    #[test]
    fn shape_preview_leaves_no_trace_and_escape_cancels() {
        let mut a = app();
        let blank = seen(&a);
        a.tool = Tool::Ellipse;
        a.press(pos2(20.0, 20.0), false, true);
        a.drag_to(&[pos2(180.0, 90.0)], false, true);
        a.drag_to(&[pos2(60.0, 60.0)], false, true);
        assert!(seen(&a).enumerate_pixels().all(|(x, y, p)| x < 62 && y < 62 || p.0 == [255; 4]));
        a.cancel();
        assert_eq!(seen(&a), blank);
        assert!(a.undo.is_empty());
    }

    #[test]
    fn fill_goes_on_the_active_layer_up_to_what_is_visible() {
        let mut a = app();
        drag(&mut a, Tool::Rect, (50.0, 20.0), (150.0, 80.0));
        a.new_layer();
        a.colors[0] = [255, 0, 0, 255];
        a.tool = Tool::Fill;
        a.press(pos2(100.0, 50.0), false, false);
        assert_eq!(seen(&a).get_pixel(100, 50).0, [255, 0, 0, 255]);
        assert_eq!(seen(&a).get_pixel(10, 10).0, [255; 4]);
        assert_eq!(a.doc.layers[0].img.get_pixel(100, 50).0, [255; 4]);
    }

    #[test]
    fn dropped_file_becomes_a_layer_under_the_pointer() {
        let path = std::env::temp_dir().join(format!("rspaint-drop-{}.png", std::process::id()));
        RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255])).save(&path).unwrap();
        let mut a = app();
        (a.snap, a.zoom, a.origin) = (false, 2.0, pos2(100.0, 50.0));
        let ctx = egui::Context::default();
        let mut frame = |time: f64, files: Vec<egui::DroppedFile>, events: Vec<Event>| {
            let input = egui::RawInput { time: Some(time), dropped_files: files, events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| a.take_drops(ui.ctx()));
            a.doc.layers.len()
        };
        let file = egui::DroppedFile { path: Some(path.clone()), ..Default::default() };
        assert_eq!(frame(0.0, vec![file], vec![]), 2, "waits to learn where the pointer is");
        assert_eq!(frame(0.1, vec![], vec![Event::PointerMoved(pos2(300.0, 150.0))]), 3);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(a.doc.layer().ink(), Some(Rect::from_center_size(pos2(100.0, 50.0), vec2(20.0, 10.0))));
        assert!(a.tool == Tool::Move && a.undo.len() == 1);
    }

    #[test]
    fn held_arrow_starts_slow_then_speeds_up_as_one_undo_step() {
        let mut a = app();
        a.place(RgbaImage::from_pixel(10, 10, Rgba([255, 0, 0, 255])), "a".into(), pos2(20.0, 50.0));
        let (start, steps) = (a.doc.layer().pos, a.undo.len());
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frames = |a: &mut App, n: usize, key: Option<bool>| {
            for i in 0..n {
                time += 1.0 / 60.0;
                let press = key.filter(|_| i == 0).map(|pressed| Event::Key {
                    key: Key::ArrowRight,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
                let input = egui::RawInput { time: Some(time), events: press.into_iter().collect(), ..Default::default() };
                let _ = ctx.run_ui(input, |ui| a.nudge(ui.ctx(), true));
            }
            a.doc.layer().pos.x - start.x
        };
        assert_eq!(frames(&mut a, 6, Some(true)), 1.0, "a tap is exactly one pixel");
        let early = frames(&mut a, 54, None);
        let late = frames(&mut a, 60, None) - early;
        assert!(early > 5.0 && late > early * 3.0, "{early} then {late}");
        frames(&mut a, 2, Some(false));
        assert_eq!(a.undo.len(), steps + 1);
        a.step(true);
        assert_eq!(a.doc.layer().pos, start);
    }

    #[test]
    fn every_menu_shortcut_is_unique_and_menus_follow_the_state() {
        let keys: Vec<_> = menu::items().filter_map(|i| i.2).collect();
        assert!(keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)));
        let mut a = app();
        assert_eq!(a.state_of(Action::Undo), (false, false));
        a.doc.active = 0;
        assert!(!a.state_of(Action::FlipX).0, "the background is locked");
        a.act(Action::NewLayer);
        a.act(Action::Grid);
        assert!(a.state_of(Action::Undo).0 && a.state_of(Action::FlipX).0);
        assert_eq!(a.state_of(Action::Grid), (true, true));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn edit_menu_reaches_the_text_box() {
        let clip = || Some("สวัสดี".to_owned());
        assert_eq!(for_text(Action::Paste, clip), Some(Event::Paste("สวัสดี".into())));
        assert_eq!(for_text(Action::Copy, clip), Some(Event::Copy));
        let Some(Event::Key { key, modifiers, .. }) = for_text(Action::Redo, clip) else { panic!() };
        assert!(key == Key::Z && modifiers.shift && modifiers.command);
        assert_eq!(for_text(Action::Save, clip), None);
    }
}
