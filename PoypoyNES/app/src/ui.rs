//! Texte et rectangles, dessinés par la carte graphique.

use fontdue::{Font, FontSettings};
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::HashMap;

pub const INK: Color = Color::RGB(0xEC, 0xEA, 0xE4);
pub const DIM: Color = Color::RGB(0x93, 0x97, 0xA3);
pub const BACK: Color = Color::RGB(0x14, 0x16, 0x1C);
pub const BAR: Color = Color::RGB(0x1E, 0x21, 0x2A);
pub const ACCENT: Color = Color::RGB(0xD9, 0x4A, 0x3D);

struct Glyph {
    tex: Option<Texture>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    advance: f32,
}

pub struct Ui {
    font: Font,
    creator: TextureCreator<WindowContext>,
    cache: HashMap<(char, u32), Glyph>,
}

impl Ui {
    pub fn new(creator: TextureCreator<WindowContext>) -> Self {
        let font = Font::from_bytes(include_bytes!("../assets/DejaVuSans.ttf") as &[u8], FontSettings::default()).unwrap();
        Ui { font, creator, cache: HashMap::new() }
    }

    fn glyph(&mut self, c: char, size: u32) -> &mut Glyph {
        let Ui { font, creator, cache } = self;
        cache.entry((c, size)).or_insert_with(|| {
            let (m, cover) = font.rasterize(c, size as f32);
            let tex = (m.width > 0 && m.height > 0)
                .then(|| {
                    let mut t =
                        creator.create_texture_static(PixelFormatEnum::RGBA32, m.width as u32, m.height as u32).ok()?;
                    let px: Vec<u8> = cover.iter().flat_map(|a| [255, 255, 255, *a]).collect();
                    t.update(None, &px, m.width * 4).ok()?;
                    t.set_blend_mode(BlendMode::Blend);
                    Some(t)
                })
                .flatten();
            Glyph { tex, x: m.xmin, y: -(m.height as i32) - m.ymin, w: m.width as u32, h: m.height as u32, advance: m.advance_width }
        })
    }

    pub fn width(&mut self, text: &str, size: u32) -> i32 {
        text.chars().map(|c| self.glyph(c, size).advance).sum::<f32>() as i32
    }

    /// Écrit une ligne ; `y` est le haut du texte.
    pub fn text(&mut self, cv: &mut Canvas<Window>, x: i32, y: i32, size: u32, color: Color, text: &str) {
        let base = y + (size as f32 * 0.93) as i32;
        let mut pen = x as f32;
        for c in text.chars() {
            let g = self.glyph(c, size);
            if let Some(t) = &mut g.tex {
                t.set_color_mod(color.r, color.g, color.b);
                let _ = cv.copy(t, None, Rect::new(pen.round() as i32 + g.x, base + g.y, g.w, g.h));
            }
            pen += g.advance;
        }
    }
    pub fn text_right(&mut self, cv: &mut Canvas<Window>, x: i32, y: i32, size: u32, color: Color, text: &str) {
        let w = self.width(text, size);
        self.text(cv, x - w, y, size, color, text);
    }
    pub fn text_center(&mut self, cv: &mut Canvas<Window>, x: i32, y: i32, size: u32, color: Color, text: &str) {
        let w = self.width(text, size);
        self.text(cv, x - w / 2, y, size, color, text);
    }
    /// Raccourcit avec « … » ce qui dépasse.
    pub fn fit(&mut self, text: &str, size: u32, max: i32) -> String {
        if self.width(text, size) <= max {
            return text.to_string();
        }
        let mut w = self.width("…", size) as f32;
        let mut out = String::new();
        for c in text.chars() {
            w += self.glyph(c, size).advance;
            if w > max as f32 {
                break;
            }
            out.push(c);
        }
        out.trim_end().to_string() + "…"
    }
    /// Coupe un message en lignes.
    pub fn wrap(&mut self, text: &str, size: u32, max: i32) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split(' ') {
            let last = lines.last_mut().unwrap();
            let next = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
            if last.is_empty() || self.width(&next, size) <= max {
                *lines.last_mut().unwrap() = next;
            } else {
                lines.push(word.to_string());
            }
        }
        lines
    }
}

pub fn fill(cv: &mut Canvas<Window>, x: i32, y: i32, w: i32, h: i32, c: Color) {
    if w > 0 && h > 0 {
        cv.set_draw_color(c);
        let _ = cv.fill_rect(Rect::new(x, y, w as u32, h as u32));
    }
}
