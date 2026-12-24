//! Turns text into pixels with the system's fonts, shaping Thai marks properly.

use crate::doc::{Layer, over};
use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, fontdb};
use eframe::egui::{FontData, FontDefinitions, FontFamily, Pos2};
use image::{Rgba, RgbaImage};

pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
    pub families: Vec<String>,
}

impl TextEngine {
    pub fn new() -> Self {
        let fonts = FontSystem::new();
        let mut families: Vec<_> = fonts
            .db()
            .faces()
            .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
            .filter(|name| !name.starts_with('.'))
            .collect();
        families.sort();
        families.dedup();
        Self { fonts, cache: SwashCache::new(), families }
    }

    /// The first installed font known to have Thai letters, for the UI and as the default.
    pub fn thai_family(&self) -> Option<&str> {
        ["Thonburi", "Leelawadee UI", "Tahoma", "Noto Sans Thai", "Noto Sans Thai UI", "Loma", "Garuda"]
            .into_iter()
            .find(|name| self.families.iter().any(|f| f == name))
    }

    /// egui ships no Thai letters, so its menus borrow a system font.
    pub fn ui_fonts(&self) -> FontDefinitions {
        let mut defs = FontDefinitions::default();
        let found = self.thai_family().and_then(|name| {
            let id = self.fonts.db().query(&fontdb::Query {
                families: &[fontdb::Family::Name(name)],
                ..Default::default()
            })?;
            self.fonts.db().with_face_data(id, |data, index| FontData {
                index,
                ..FontData::from_owned(data.to_vec())
            })
        });
        if let Some(data) = found {
            defs.font_data.insert("thai".into(), data.into());
            defs.families.entry(FontFamily::Proportional).or_default().insert(0, "thai".into());
            defs.families.entry(FontFamily::Monospace).or_default().push("thai".into());
        }
        egui_phosphor::add_to_fonts(&mut defs, egui_phosphor::Variant::Regular);
        defs
    }

    /// The text as an image trimmed to its ink, plus where that sits relative to
    /// the text's top-left corner. None if there is nothing to see.
    pub fn render(&mut self, text: &str, family: &str, size: f32, color: Rgba<u8>) -> Option<(RgbaImage, Pos2)> {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.4));
        buffer.set_size(None, None);
        let attrs = Attrs::new().family(Family::Name(family));
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let (mut w, mut h) = (0.0_f32, 0.0_f32);
        for run in buffer.layout_runs() {
            w = w.max(run.line_w);
            h = h.max(run.line_top + run.line_height);
        }
        // Slanted letters and stacked marks may stick out of the line box.
        let pad = size.ceil();
        let side = |v: f32| ((v + 2.0 * pad) as u32).clamp(1, crate::doc::MAX_SIDE);
        let mut img = RgbaImage::new(side(w), side(h));
        let ink = Color::rgba(color[0], color[1], color[2], color[3]);
        buffer.draw(&mut self.fonts, &mut self.cache, ink, |x, y, w, h, c| {
            for (dx, dy) in (0..h as i32).flat_map(|dy| (0..w as i32).map(move |dx| (dx, dy))) {
                let (x, y) = (x + dx + pad as i32, y + dy + pad as i32);
                if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                    over(img.get_pixel_mut(x as u32, y as u32), Rgba([c.r(), c.g(), c.b(), c.a()]), 1.0);
                }
            }
        });
        let layer = Layer::new("", img, Pos2::new(-pad, -pad));
        let area = layer.ink()?;
        Some((layer.crop(area), area.min))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_text_and_nothing_for_blanks() {
        let mut t = TextEngine::new();
        let black = Rgba([0, 0, 0, 255]);
        let family = t.families[0].clone();
        assert!(t.render("  \n ", &family, 40.0, black).is_none());
        let (one, _) = t.render("สวัสดี", &family, 40.0, black).unwrap();
        let (two, _) = t.render("สวัสดี\nที่นี่", &family, 40.0, black).unwrap();
        assert!(one.width() > 40 && two.height() > one.height() + 30);
    }
}
