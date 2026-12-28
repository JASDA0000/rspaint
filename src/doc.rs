//! The picture itself: layers, pixels, snapping and files. No UI in here.
//! Every rectangle is in canvas pixels, with whole-number edges.

use crate::heal;
use crate::lang::tr;
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage, imageops};
use std::error::Error;
use std::fmt::Write as _;
use std::hash::BuildHasher;
use std::io::{Cursor, Read, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Largest canvas or layer side: the biggest texture every GPU backend accepts.
pub const MAX_SIDE: u32 = 8192;
pub const WHITE: Rgba<u8> = Rgba([255; 4]);

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct Layer {
    pub id: u64,
    /// Changes whenever the pixels do, so textures know when to reload.
    pub rev: u64,
    pub name: String,
    pub visible: bool,
    /// Locked layers can be painted on but not moved.
    pub locked: bool,
    pub opacity: f32,
    pub pos: Pos2,
    /// Shared with the undo history; copied only when painted on.
    pub img: Arc<RgbaImage>,
}

#[derive(Clone, Copy)]
pub enum Ink {
    Color(Rgba<u8>),
    Erase(f32),
}

/// One brush stroke or shape. Remembering the strongest coverage per pixel keeps
/// a see-through stroke even where it crosses itself.
pub struct Stroke {
    before: Arc<RgbaImage>,
    mask: Vec<u8>,
}

impl Stroke {
    pub fn new(layer: &Layer) -> Self {
        Self { before: layer.img.clone(), mask: vec![0; layer.img.pixels().len()] }
    }

    /// Takes back what this stroke painted inside `area`.
    pub fn restore(&mut self, layer: &mut Layer, area: Rect) {
        let area = area.intersect(layer.rect());
        if !area.is_positive() {
            return;
        }
        let (origin, w) = (layer.pos, layer.img.width());
        let img = layer.pixels();
        for (x, y) in cells(area.translate(-origin.to_vec2())) {
            self.mask[(y * w + x) as usize] = 0;
            img.put_pixel(x, y, *self.before.get_pixel(x, y));
        }
    }
}

/// Every pixel of a rectangle that has no negative coordinates.
fn cells(r: Rect) -> impl Iterator<Item = (u32, u32)> {
    (r.min.y as u32..r.max.y as u32)
        .flat_map(move |y| (r.min.x as u32..r.max.x as u32).map(move |x| (x, y)))
}

impl Layer {
    pub fn new(name: impl Into<String>, img: RgbaImage, pos: Pos2) -> Self {
        Self {
            id: next_id(),
            rev: next_id(),
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            pos,
            img: Arc::new(img),
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, size_of(&self.img))
    }

    fn pixels(&mut self) -> &mut RgbaImage {
        self.rev = next_id();
        Arc::make_mut(&mut self.img)
    }

    pub fn set(&mut self, img: RgbaImage, pos: Pos2) {
        self.rev = next_id();
        self.img = Arc::new(img);
        self.pos = pos;
    }

    /// The smallest rectangle holding everything that is not fully transparent.
    pub fn ink(&self) -> Option<Rect> {
        let (w, h) = self.img.dimensions();
        let solid = |x, y| self.img.get_pixel(x, y)[3] > 0;
        let top = (0..h).find(|&y| (0..w).any(|x| solid(x, y)))?;
        let bottom = (top..h).rev().find(|&y| (0..w).any(|x| solid(x, y)))?;
        let left = (0..w).find(|&x| (top..=bottom).any(|y| solid(x, y)))?;
        let right = (left..w).rev().find(|&x| (top..=bottom).any(|y| solid(x, y)))?;
        let r = Rect::from_min_max(
            pos2(left as f32, top as f32),
            pos2(right as f32 + 1.0, bottom as f32 + 1.0),
        );
        Some(r.translate(self.pos.to_vec2()))
    }

    pub fn alpha_at(&self, p: Pos2) -> u8 {
        let q = (p - self.pos).floor();
        if q.x < 0.0 || q.y < 0.0 {
            return 0;
        }
        self.img.get_pixel_checked(q.x as u32, q.y as u32).map_or(0, |px| px[3])
    }

    /// Copies `area`; whatever the layer does not cover comes out transparent.
    pub fn crop(&self, area: Rect) -> RgbaImage {
        let mut out = RgbaImage::new(area.width() as u32, area.height() as u32);
        let d = self.pos - area.min;
        imageops::replace(&mut out, &*self.img, d.x as i64, d.y as i64);
        out
    }

    /// Grows the layer so the whole canvas can be painted on.
    pub fn cover(&mut self, canvas: Rect) {
        if !self.rect().contains_rect(canvas) {
            let area = extent(self.rect(), canvas);
            self.set(self.crop(area), area.min);
        }
    }

    /// Paints where `coverage` (0 to 1, asked at pixel centres) is above zero.
    /// Returns the part that may have changed.
    pub fn paint(
        &mut self,
        stroke: &mut Stroke,
        area: Rect,
        ink: Ink,
        coverage: impl Fn(Pos2) -> f32,
    ) -> Rect {
        let area = Rect::from_min_max(area.min.floor(), area.max.ceil()).intersect(self.rect());
        if !area.is_positive() {
            return Rect::NOTHING;
        }
        let (origin, w) = (self.pos.to_vec2(), self.img.width());
        let img = self.pixels();
        for (x, y) in cells(area.translate(-origin)) {
            let centre = pos2(x as f32 + 0.5, y as f32 + 0.5) + origin;
            let c = (coverage(centre).clamp(0.0, 1.0) * 255.0).round() as u8;
            let strongest = &mut stroke.mask[(y * w + x) as usize];
            if c <= *strongest {
                continue;
            }
            *strongest = c;
            let k = f32::from(c) / 255.0;
            let mut px = *stroke.before.get_pixel(x, y);
            match ink {
                Ink::Color(color) => over(&mut px, color, k),
                Ink::Erase(strength) => {
                    px[3] = (f32::from(px[3]) * (1.0 - k * strength)).round() as u8;
                }
            }
            img.put_pixel(x, y, px);
        }
        area
    }

    pub fn clear(&mut self, area: Rect) {
        let mut stroke = Stroke::new(self);
        self.paint(&mut stroke, area, Ink::Erase(1.0), |_| 1.0);
    }

    /// Clears `area` with an edge that fades out over `feather` pixels, inwards.
    /// Sides on the edge of the canvas stay sharp, or a faint rim would be left there.
    pub fn clear_soft(&mut self, area: Rect, feather: f32, canvas: Rect) {
        let feather = feather.min(area.size().min_elem() / 2.0);
        let mut fade = area;
        if area.min.x <= canvas.min.x { fade.min.x -= feather }
        if area.min.y <= canvas.min.y { fade.min.y -= feather }
        if area.max.x >= canvas.max.x { fade.max.x += feather }
        if area.max.y >= canvas.max.y { fade.max.y += feather }
        let mut stroke = Stroke::new(self);
        self.paint(&mut stroke, area, Ink::Erase(1.0), |p| {
            let t = (-to_box(p, fade) / feather).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        });
    }

    /// Makes `area`, or only the text in it, look like what is around it.
    /// False, and no change, if there is nothing to work with or once `stop` is set.
    pub fn blend(&mut self, area: Rect, only_text: bool, stop: &AtomicBool) -> bool {
        let area = area.intersect(self.rect());
        if !area.is_positive() {
            return false;
        }
        let mut img = (*self.img).clone();
        let done = heal::fill(&mut img, self.inside(area), only_text, stop);
        if done {
            self.set(img, self.pos);
        }
        done
    }

    /// Turns `area`, or only the text in it, into blocks of `block` pixels.
    /// False, and no change, if there is nothing to work with.
    pub fn pixelate(&mut self, area: Rect, block: f32, only_text: bool) -> bool {
        let area = area.intersect(self.rect());
        if !area.is_positive() {
            return false;
        }
        // Whole blocks around the text: its outline alone could still be read.
        let mask = only_text.then(|| heal::text(&self.img, self.inside(area), block as usize));
        if mask == Some(None) {
            return false;
        }
        let blocks = (area.size() / block).ceil();
        let mut small = resize(&self.crop(area), blocks.x as u32, blocks.y as u32);
        // Plain averages of text can be worked back, so swap some neighbours, never the same way.
        let dice = std::hash::RandomState::new();
        for (x, y) in cells(Rect::from_min_size(Pos2::ZERO, blocks)) {
            let (nx, ny) = [(x, y), (x + 1, y), (x, y + 1)][(dice.hash_one((x, y)) % 3) as usize];
            if nx < small.width() && ny < small.height() {
                let (a, b) = (*small.get_pixel(x, y), *small.get_pixel(nx, ny));
                small.put_pixel(x, y, b);
                small.put_pixel(nx, ny, a);
            }
        }
        let origin = (area.min - self.pos).to_pos2();
        let img = self.pixels();
        for (i, (x, y)) in cells(Rect::from_min_size(Pos2::ZERO, area.size())).enumerate() {
            if mask.as_ref().is_none_or(|m| m.as_ref().is_some_and(|m| m[i])) {
                let px = *small.get_pixel((x as f32 / block) as u32, (y as f32 / block) as u32);
                img.put_pixel(origin.x as u32 + x, origin.y as u32 + y, px);
            }
        }
        true
    }

    /// `area` in the layer's own pixels: x, y, width, height.
    fn inside(&self, area: Rect) -> [u32; 4] {
        let (at, size) = (area.min - self.pos, area.size());
        [at.x, at.y, size.x, size.y].map(|v| v as u32)
    }

    /// Stretches the part inside `from` to fill `to`; the rest of the layer is dropped.
    pub fn resize(&mut self, from: Rect, to: Rect) {
        let img = resize(&self.crop(from), to.width() as u32, to.height() as u32);
        self.set(img, to.min);
    }

    /// Flips or turns the layer's contents around their own centre.
    pub fn turn(&mut self, f: impl Fn(&RgbaImage) -> RgbaImage) {
        if let Some(ink) = self.ink() {
            let img = f(&self.crop(ink));
            let pos = (ink.center() - size_of(&img) / 2.0).round();
            self.set(img, pos);
        }
    }
}

pub fn size_of(img: &RgbaImage) -> Vec2 {
    vec2(img.width() as f32, img.height() as f32)
}

/// `r` and the canvas together.
/// shortcut: past MAX_SIDE only the canvas part is kept; tile the textures if that ever matters.
fn extent(r: Rect, canvas: Rect) -> Rect {
    let all = r.union(canvas);
    if all.width().max(all.height()) > MAX_SIDE as f32 { canvas } else { all }
}

/// Source-over blending of straight-alpha pixels; `k` scales the source alpha.
pub fn over(dst: &mut Rgba<u8>, src: Rgba<u8>, k: f32) {
    let sa = f32::from(src[3]) / 255.0 * k;
    if sa <= 0.0 {
        return;
    }
    let da = f32::from(dst[3]) / 255.0 * (1.0 - sa);
    let a = sa + da;
    for c in 0..3 {
        dst[c] = ((f32::from(src[c]) * sa + f32::from(dst[c]) * da) / a).round() as u8;
    }
    dst[3] = (a * 255.0).round() as u8;
}

/// What the visible layers, bottom first, look like together inside `area`.
pub fn flatten<'a>(layers: impl IntoIterator<Item = &'a Layer>, area: Rect) -> RgbaImage {
    let mut out = RgbaImage::new(area.width() as u32, area.height() as u32);
    for l in layers.into_iter().filter(|l| l.visible) {
        let r = l.rect().intersect(area);
        if !r.is_positive() {
            continue;
        }
        let (dx, dy) = ((area.min.x - l.pos.x) as i32, (area.min.y - l.pos.y) as i32);
        for (x, y) in cells(r.translate(-area.min.to_vec2())) {
            let src = *l.img.get_pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32);
            over(out.get_pixel_mut(x, y), src, l.opacity);
        }
    }
    out
}

pub fn resize(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    // Transparent pixels must weigh nothing, or their hidden colour bleeds into the edges.
    let mut img = img.clone();
    for px in img.pixels_mut() {
        let a = u16::from(px[3]);
        for c in 0..3 {
            px[c] = ((u16::from(px[c]) * a + 127) / 255) as u8;
        }
    }
    let mut out = imageops::resize(&img, w.max(1), h.max(1), imageops::FilterType::CatmullRom);
    for px in out.pixels_mut().filter(|px| px[3] > 0) {
        let a = f32::from(px[3]) / 255.0;
        for c in 0..3 {
            px[c] = (f32::from(px[c]) / a).round() as u8;
        }
    }
    out
}

/// Shrinks (never enlarges) to fit inside `max`, keeping the proportions.
pub fn fit(img: RgbaImage, max: Vec2) -> RgbaImage {
    let size = size_of(&img);
    let k = (max / size).min_elem();
    if k >= 1.0 {
        return img;
    }
    let s = (size * k).round();
    resize(&img, s.x as u32, s.y as u32)
}

/// Marks (1) the pixels connected to (x, y) whose colour is within `tolerance` of it.
pub fn flood(img: &RgbaImage, x: u32, y: u32, tolerance: u8) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let seed = *img.get_pixel(x, y);
    let near = |x, y| {
        let px: &Rgba<u8> = img.get_pixel(x, y);
        (0..4).all(|c| px[c].abs_diff(seed[c]) <= tolerance)
    };
    let mut mask = vec![0; (w * h) as usize];
    let mut todo = vec![(x, y)];
    while let Some((x, y)) = todo.pop() {
        let m = &mut mask[(y * w + x) as usize];
        if *m == 1 || !near(x, y) {
            continue;
        }
        *m = 1;
        if x > 0 { todo.push((x - 1, y)) }
        if y > 0 { todo.push((x, y - 1)) }
        if x + 1 < w { todo.push((x + 1, y)) }
        if y + 1 < h { todo.push((x, y + 1)) }
    }
    mask
}

// Signed distances in pixels: negative inside the shape.

pub fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (ab, ap) = (b - a, p - a);
    let len = ab.length_sq();
    let t = if len == 0.0 { 0.0 } else { (ap.dot(ab) / len).clamp(0.0, 1.0) };
    (ap - ab * t).length()
}

pub fn to_box(p: Pos2, r: Rect) -> f32 {
    let q = (p - r.center()).abs() - r.size() / 2.0;
    q.max(Vec2::ZERO).length() + q.max_elem().min(0.0)
}

pub fn to_ellipse(p: Pos2, r: Rect) -> f32 {
    let (d, radii) = (p - r.center(), r.size() / 2.0);
    let (k0, k1) = ((d / radii).length(), (d / (radii * radii)).length());
    if k1 == 0.0 { -radii.min_elem() } else { k0 * (k0 - 1.0) / k1 }
}

/// How far to move so that one of `edges` (start, end, centre) lands on a line,
/// and which line that is. Object lines pull from `reach` away; the grid always pulls,
/// but only on the start and end edges.
pub fn snap_axis(edges: &[f32], lines: &[f32], grid: Option<f32>, reach: f32) -> Option<(f32, f32)> {
    let objects = edges
        .iter()
        .flat_map(|e| lines.iter().map(move |l| (l - e, *l)))
        .filter(|(d, _)| d.abs() <= reach);
    let grid = grid.into_iter().flat_map(|g| {
        edges.iter().take(2).map(move |e| {
            let l = (e / g).round() * g;
            (l - e, l)
        })
    });
    objects.chain(grid).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}

#[derive(Clone)]
pub struct Doc {
    pub w: u32,
    pub h: u32,
    /// Bottom first, never empty.
    pub layers: Vec<Layer>,
    pub active: usize,
}

impl Doc {
    pub fn new(img: RgbaImage) -> Self {
        let (w, h) = img.dimensions();
        let mut base = Layer::new(tr("Background", "พื้นหลัง"), img, Pos2::ZERO);
        base.locked = true;
        Self { w, h, layers: vec![base], active: 0 }
    }

    pub fn canvas(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(self.w as f32, self.h as f32))
    }

    pub fn layer(&mut self) -> &mut Layer {
        &mut self.layers[self.active]
    }

    /// Adds a layer just above the active one and makes it active.
    pub fn add(&mut self, layer: Layer) {
        self.active += 1;
        self.layers.insert(self.active, layer);
    }

    /// Moves the pixels inside `area` onto a new layer. False if there were none.
    pub fn lift(&mut self, area: Rect) -> bool {
        let piece = Layer::new(tr("Cutout", "ส่วนที่ตัด"), self.layer().crop(area), area.min);
        if piece.ink().is_none() {
            return false;
        }
        self.layer().clear(area);
        self.add(piece);
        true
    }

    pub fn merge_down(&mut self) {
        let canvas = self.canvas();
        let top = self.layers.remove(self.active);
        self.active -= 1;
        let low = self.layer();
        let area = extent(low.rect().union(top.rect()), canvas);
        low.set(flatten([&*low, &top], area), area.min);
        low.opacity = 1.0;
    }

    pub fn crop(&mut self, area: Rect) {
        (self.w, self.h) = (area.width() as u32, area.height() as u32);
        for l in &mut self.layers {
            l.pos -= area.min.to_vec2();
        }
    }

    /// Moves the edges of the canvas to `area`. A plain white background goes along, so that
    /// the new part is white too.
    pub fn reframe(&mut self, area: Rect) {
        let base = &self.layers[0];
        let white = base.rect().contains_rect(self.canvas()) && base.img.pixels().all(|p| *p == WHITE);
        self.crop(area);
        if white {
            self.layers[0].set(RgbaImage::from_pixel(self.w, self.h, WHITE), Pos2::ZERO);
        }
    }

    pub fn scale(&mut self, w: u32, h: u32) {
        let k = vec2(w as f32 / self.w as f32, h as f32 / self.h as f32);
        for l in &mut self.layers {
            let r = l.rect();
            let size = (r.size() * k).round().clamp(Vec2::splat(1.0), Vec2::splat(MAX_SIDE as f32));
            l.resize(r, Rect::from_min_size((r.min.to_vec2() * k).to_pos2().round(), size));
        }
        (self.w, self.h) = (w, h);
    }

    /// Lines the pointer can snap to, as [x, y]: the canvas and every other visible layer.
    pub fn snap_lines(&self) -> [Vec<f32>; 2] {
        let others = self.layers.iter().enumerate();
        let others = others.filter(|(i, l)| *i != self.active && l.visible).filter_map(|(_, l)| l.ink());
        let (mut xs, mut ys) = (vec![], vec![]);
        for r in std::iter::once(self.canvas()).chain(others) {
            xs.extend([r.min.x, r.center().x, r.max.x]);
            ys.extend([r.min.y, r.center().y, r.max.y]);
        }
        [xs, ys]
    }

    /// OpenRaster: a zip of PNGs that Krita and GIMP open with the layers intact.
    pub fn to_ora(&self) -> Result<Vec<u8>, Box<dyn Error>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        // The format wants `mimetype` first and uncompressed; PNG is compressed already.
        let plain = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut put = |name: &str, data: &[u8]| -> Result<(), Box<dyn Error>> {
            zip.start_file(name, plain)?;
            Ok(zip.write_all(data)?)
        };
        put("mimetype", b"image/openraster")?;
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<image version=\"0.0.3\" w=\"{}\" h=\"{}\">\n<stack>\n",
            self.w, self.h
        );
        for (i, l) in self.layers.iter().enumerate().rev() {
            let src = format!("data/layer{i}.png");
            put(&src, &png(&l.img)?)?;
            writeln!(
                xml,
                "<layer name=\"{}\" src=\"{src}\" x=\"{}\" y=\"{}\" opacity=\"{}\" visibility=\"{}\" edit-locked=\"{}\" selected=\"{}\" composite-op=\"svg:src-over\"/>",
                escape(&l.name),
                l.pos.x,
                l.pos.y,
                l.opacity,
                if l.visible { "visible" } else { "hidden" },
                l.locked,
                i == self.active,
            )?;
        }
        xml.push_str("</stack>\n</image>\n");
        put("stack.xml", xml.as_bytes())?;
        let merged = flatten(&self.layers, self.canvas());
        put("mergedimage.png", &png(&merged)?)?;
        put("Thumbnails/thumbnail.png", &png(&fit(merged, Vec2::splat(256.0)))?)?;
        Ok(zip.finish()?.into_inner())
    }

    /// shortcut: groups are flattened into one list and blend modes ignored,
    /// so files using those look different here; add both if such files turn up.
    pub fn from_ora(data: &[u8]) -> Result<Self, Box<dyn Error>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
        let mut get = |name: &str| -> Result<Vec<u8>, Box<dyn Error>> {
            let mut out = vec![];
            zip.by_name(name)?.take(1 << 30).read_to_end(&mut out)?;
            Ok(out)
        };
        let xml = String::from_utf8(get("stack.xml")?)?;
        let tree = roxmltree::Document::parse(&xml)?;
        let root = tree.root_element();
        let side = |key| match root.attribute(key).and_then(|v| v.parse().ok()) {
            Some(n @ 1..=MAX_SIDE) => Ok(n),
            _ => Err(format!("{} 1–{MAX_SIDE}", tr("Image size in the file must be within", "ขนาดภาพในไฟล์ต้องอยู่ในช่วง"))),
        };
        let mut doc = Self { w: side("w")?, h: side("h")?, layers: vec![], active: 0 };
        let mut nodes: Vec<_> = root.descendants().filter(|n| n.has_tag_name("layer")).collect();
        nodes.reverse();
        for (i, n) in nodes.into_iter().enumerate() {
            let file = get(n.attribute("src").ok_or(tr("A layer has no picture", "เลเยอร์ไม่มีไฟล์ภาพ"))?)?;
            let img = ImageReader::with_format(Cursor::new(file), ImageFormat::Png).decode()?.into_rgba8();
            if img.width().max(img.height()) > MAX_SIDE {
                return Err(format!("{} {MAX_SIDE} px", tr("A layer is larger than", "มีเลเยอร์ใหญ่เกิน")).into());
            }
            let at = |key| n.attribute(key).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0) as f32;
            let mut l = Layer::new(n.attribute("name").unwrap_or(tr("Layer", "เลเยอร์")), img, pos2(at("x"), at("y")));
            let opacity = n.attribute("opacity").and_then(|v| v.parse::<f32>().ok());
            l.opacity = opacity.filter(|o| o.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
            l.visible = n.attribute("visibility") != Some("hidden");
            l.locked = n.attribute("edit-locked") == Some("true");
            if n.attribute("selected") == Some("true") {
                doc.active = i;
            }
            doc.layers.push(l);
        }
        if doc.layers.is_empty() { Err(tr("This file has no layers", "ไฟล์นี้ไม่มีเลเยอร์").into()) } else { Ok(doc) }
    }
}

fn png(img: &RgbaImage) -> image::ImageResult<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

fn escape(s: &str) -> String {
    // Control characters are illegal in XML even when escaped.
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// Reads any supported picture, turned upright the way the camera meant it.
pub fn load_image(path: &Path) -> image::ImageResult<RgbaImage> {
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let turn = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(turn);
    Ok(img.into_rgba8())
}

/// Writes a flat picture; the format follows the file extension.
pub fn save_image(img: RgbaImage, path: &Path) -> image::ImageResult<()> {
    if matches!(ImageFormat::from_path(path)?, ImageFormat::Png | ImageFormat::WebP) {
        return img.save(path);
    }
    // The other formats have no transparency, so put the picture on white paper.
    let mut paper = RgbaImage::from_pixel(img.width(), img.height(), Rgba([255; 4]));
    for (dst, src) in paper.pixels_mut().zip(img.pixels()) {
        over(dst, *src, 1.0);
    }
    DynamicImage::ImageRgba8(paper).into_rgb8().save(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
    const WHITE: Rgba<u8> = Rgba([255; 4]);

    fn solid(w: u32, h: u32, c: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(w, h, c)
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn snapping_prefers_the_nearest_line() {
        // An object line within reach.
        assert_eq!(snap_axis(&[97.0, 147.0, 122.0], &[100.0], None, 5.0), Some((3.0, 100.0)));
        // Too far away, and no grid to fall back on.
        assert_eq!(snap_axis(&[90.0], &[100.0], None, 5.0), None);
        // The grid pulls from any distance, by whichever edge is closest.
        assert_eq!(snap_axis(&[10.0, 63.0, 36.5], &[], Some(32.0), 5.0), Some((1.0, 64.0)));
        // The centre does not snap to the grid.
        assert_eq!(snap_axis(&[10.0, 54.0, 32.0], &[], Some(32.0), 5.0), Some((-10.0, 0.0)));
        // An object line wins a tie.
        assert_eq!(snap_axis(&[30.0], &[28.0], Some(32.0), 5.0), Some((-2.0, 28.0)));
    }

    #[test]
    fn see_through_stroke_does_not_darken_where_it_overlaps() {
        let mut l = Layer::new("", solid(10, 10, WHITE), Pos2::ZERO);
        let mut s = Stroke::new(&l);
        let half = Ink::Color(Rgba([0, 0, 0, 128]));
        l.paint(&mut s, rect(0.0, 0.0, 6.0, 10.0), half, |_| 1.0);
        l.paint(&mut s, rect(4.0, 0.0, 10.0, 10.0), half, |_| 1.0);
        assert_eq!(l.img.get_pixel(1, 1), l.img.get_pixel(5, 5));
        s.restore(&mut l, rect(0.0, 0.0, 10.0, 10.0));
        assert!(l.img.pixels().all(|p| *p == WHITE));
    }

    #[test]
    fn soft_clearing_fades_inwards_but_not_at_the_canvas_edge() {
        let mut l = Layer::new("", solid(100, 60, Rgba([9, 9, 9, 255])), Pos2::ZERO);
        let canvas = l.rect();
        l.clear_soft(rect(0.0, 10.0, 60.0, 50.0), 10.0, canvas);
        let alpha = |x, y| l.img.get_pixel(x, y)[3];
        assert_eq!((alpha(0, 30), alpha(30, 30)), (0, 0));
        let edge: Vec<_> = (48..61).map(|x| alpha(x, 30)).collect();
        assert!(edge.is_sorted() && edge[0] == 0 && edge[6] > 60 && edge[6] < 200, "{edge:?}");
        assert_eq!((alpha(60, 30), alpha(30, 9), alpha(30, 50)), (255, 255, 255));
    }

    #[test]
    fn pixelating_hides_text_and_can_leave_the_rest() {
        let mut img = solid(80, 40, Rgba([255; 4]));
        for y in 10..26 { img.put_pixel(30, y, Rgba([0, 0, 0, 255])) }
        for y in 0..40 { img.put_pixel(70, y, Rgba([0, 0, 0, 255])) }
        for only_text in [false, true] {
            let mut l = Layer::new("", img.clone(), pos2(5.0, 5.0));
            assert!(l.pixelate(rect(5.0, 5.0, 65.0, 45.0), 8.0, only_text));
            assert!(l.img.enumerate_pixels().all(|(x, _, p)| x >= 60 || p[0] > 100), "the stroke is gone");
            assert!(l.img.enumerate_pixels().any(|(x, _, p)| x < 60 && p[0] < 250), "but not without a trace");
            assert!(l.img.enumerate_pixels().all(|(x, y, p)| x < 60 || p == img.get_pixel(x, y)));
        }
        let mut blank = Layer::new("", solid(80, 40, Rgba([255; 4])), Pos2::ZERO);
        assert!(!blank.pixelate(rect(0.0, 0.0, 60.0, 40.0), 8.0, true));
    }

    #[test]
    fn painting_leaves_the_undo_copy_alone() {
        let mut doc = Doc::new(solid(8, 8, WHITE));
        let before = doc.clone();
        doc.layer().clear(rect(0.0, 0.0, 4.0, 8.0));
        assert_eq!(doc.layer().ink(), Some(rect(4.0, 0.0, 8.0, 8.0)));
        assert!(before.layers[0].img.pixels().all(|p| *p == WHITE));
        assert_ne!(before.layers[0].rev, doc.layers[0].rev);
    }

    #[test]
    fn layers_hanging_off_the_canvas_keep_their_pixels() {
        let mut l = Layer::new("", solid(4, 4, RED), pos2(-2.0, -2.0));
        l.cover(rect(0.0, 0.0, 10.0, 10.0));
        assert_eq!(l.rect(), rect(-2.0, -2.0, 10.0, 10.0));
        assert_eq!(l.ink(), Some(rect(-2.0, -2.0, 2.0, 2.0)));
        assert_eq!((l.alpha_at(pos2(1.5, 1.5)), l.alpha_at(pos2(2.5, 1.5))), (255, 0));
    }

    #[test]
    fn merging_looks_the_same_as_before() {
        let mut doc = Doc::new(solid(6, 6, WHITE));
        doc.layer().opacity = 0.5;
        doc.add(Layer::new("", solid(4, 4, RED), pos2(3.0, 3.0)));
        doc.layer().opacity = 0.5;
        let seen = flatten(&doc.layers, doc.canvas());
        doc.merge_down();
        assert_eq!((doc.layers.len(), doc.active), (1, 0));
        assert_eq!(flatten(&doc.layers, doc.canvas()), seen);
        // The part outside the canvas survives too.
        assert_eq!(doc.layer().ink(), Some(rect(0.0, 0.0, 7.0, 7.0)));
    }

    #[test]
    fn lifting_moves_pixels_to_a_new_layer() {
        let mut doc = Doc::new(solid(6, 6, RED));
        assert!(doc.lift(rect(1.0, 1.0, 3.0, 3.0)));
        assert_eq!(doc.layer().ink(), Some(rect(1.0, 1.0, 3.0, 3.0)));
        assert_eq!(doc.layers[0].alpha_at(pos2(2.0, 2.0)), 0);
        doc.active = 0;
        assert!(!doc.lift(rect(1.0, 1.0, 3.0, 3.0)), "nothing left to lift");
        assert_eq!(doc.layers.len(), 2);
    }

    #[test]
    fn flood_stops_at_edges_and_corners() {
        let mut img = solid(5, 5, WHITE);
        for i in 0..5 {
            img.put_pixel(i, i, RED);
        }
        let mask = flood(&img, 4, 0, 10);
        assert_eq!(mask.iter().filter(|m| **m == 1).count(), 10);
        assert_eq!(mask[4 * 5], 0, "must not leak through the diagonal");
        assert!(flood(&img, 4, 0, 255).iter().all(|m| *m == 1));
    }

    #[test]
    fn resizing_does_not_darken_transparent_edges() {
        let mut img = RgbaImage::new(8, 8);
        for (x, y) in cells(rect(2.0, 2.0, 6.0, 6.0)) {
            img.put_pixel(x, y, WHITE);
        }
        let big = resize(&img, 24, 24);
        assert!(big.pixels().filter(|p| p[3] > 20).all(|p| p[0] > 240));
        assert_eq!(size_of(&fit(solid(200, 100, RED), vec2(50.0, 50.0))), vec2(50.0, 25.0));
        assert_eq!(size_of(&fit(solid(20, 10, RED), vec2(50.0, 50.0))), vec2(20.0, 10.0));
    }

    #[test]
    fn project_file_round_trips() {
        let mut doc = Doc::new(solid(6, 5, WHITE));
        doc.add(Layer::new("รูป <1> & \"สอง\"", solid(3, 2, Rgba([9, 8, 7, 100])), pos2(-1.0, 4.0)));
        doc.layer().opacity = 0.25;
        doc.layer().visible = false;
        doc.add(Layer::new("top", solid(1, 1, RED), Pos2::ZERO));
        doc.active = 1;
        let back = Doc::from_ora(&doc.to_ora().unwrap()).unwrap();
        assert_eq!((back.w, back.h, back.active, back.layers.len()), (6, 5, 1, 3));
        for (a, b) in doc.layers.iter().zip(&back.layers) {
            assert_eq!((&a.name, a.visible, a.locked, a.opacity), (&b.name, b.visible, b.locked, b.opacity));
            assert_eq!((a.pos, &a.img), (b.pos, &b.img));
        }
        assert!(Doc::from_ora(b"not a zip").is_err());
    }

    #[test]
    fn jpeg_export_puts_transparency_on_white() {
        let path = std::env::temp_dir().join(format!("rspaint-test-{}.jpg", std::process::id()));
        save_image(RgbaImage::new(16, 16), &path).unwrap();
        let back = load_image(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(back.pixels().all(|p| p[0] > 250 && p[3] == 255));
    }
}
