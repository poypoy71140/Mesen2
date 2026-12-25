//! Dessin : rectangles, arrondis, texte et images, dans un repère de 720 unités de haut.

use fontdue::{Font, FontSettings};
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::HashMap;

// Couleurs reprises de l'interface Mini NES (0xAARRGGBB).
pub const BODY: u32 = 0xFFD9_D6CE;
pub const BODY_SHADE: u32 = 0xFFC4_C0B6;
pub const BACK: u32 = 0xFFA9_A59C;
pub const BAND: u32 = 0xFF8E_8A81;
pub const DARK: u32 = 0xFF24_2427;
pub const PANEL: u32 = 0xFF35_353A;
pub const SLOT: u32 = 0xFF1A_1A1C;
pub const RED: u32 = 0xFFC4_161C;
pub const WHITE: u32 = 0xFFF6_F4EE;
pub const GRAY: u32 = 0xFFA5_A3A0;
pub const DOT: u32 = 0xFFCF_CBC1;
pub const SHADOW: u32 = 0x5000_0000;
pub const VEIL: u32 = 0xB000_0000;
pub const LIT: u32 = 0xF0FF_B02E;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn inflate(self, d: f32) -> R {
        R::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
    pub fn shift(self, dx: f32, dy: f32) -> R {
        R { x: self.x + dx, y: self.y + dy, ..self }
    }
    pub fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    /// Rectangle de cette taille, au centre de celui-ci.
    pub fn center(self, w: f32, h: f32) -> R {
        R::new(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }
}

struct Glyph {
    tex: Option<Texture>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Image chargée, avec une version réduite pour les miniatures.
pub struct Picture {
    pub tex: Texture,
    pub small: Option<Texture>,
    pub w: f32,
    pub h: f32,
}

impl Picture {
    pub fn free(self) {
        // SAFETY : la texture n'est plus utilisée, et la fenêtre existe encore.
        unsafe {
            self.tex.destroy();
            if let Some(t) = self.small {
                t.destroy();
            }
        }
    }
}

pub struct Gfx {
    pub cv: Canvas<Window>,
    creator: TextureCreator<WindowContext>,
    pixel: Font,
    sans: Font,
    cache: HashMap<(char, u32), Glyph>,
    disc: Texture,
    /// Échelle et décalage entre le repère de dessin et les pixels.
    scale: f32,
    origin: (f32, f32),
}

const DISC: usize = 128;

fn color(c: u32) -> Color {
    Color::RGBA((c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8)
}

fn make_disc(creator: &TextureCreator<WindowContext>) -> Result<Texture, String> {
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
    let mut t = creator.create_texture_static(PixelFormatEnum::RGBA32, DISC as u32, DISC as u32).map_err(|e| e.to_string())?;
    let mid = (DISC as f32 - 1.0) / 2.0;
    let px: Vec<u8> = (0..DISC * DISC)
        .flat_map(|i| {
            let d = ((i % DISC) as f32 - mid).hypot((i / DISC) as f32 - mid);
            [255, 255, 255, ((DISC as f32 / 2.0 - d).clamp(0.0, 1.0) * 255.0) as u8]
        })
        .collect();
    t.update(None, &px, DISC * 4).map_err(|e| e.to_string())?;
    t.set_blend_mode(BlendMode::Blend);
    Ok(t)
}

impl Gfx {
    pub fn new(cv: Canvas<Window>) -> Result<Self, String> {
        let creator = cv.texture_creator();
        let font = |b: &[u8]| Font::from_bytes(b, FontSettings::default()).map_err(str::to_string);
        let mut g = Gfx {
            pixel: font(include_bytes!("../assets/PressStart2P.ttf"))?,
            sans: font(include_bytes!("../assets/DejaVuSans.ttf"))?,
            disc: make_disc(&creator)?,
            cache: HashMap::new(),
            scale: 1.0,
            origin: (0.0, 0.0),
            creator,
            cv,
        };
        g.cv.set_blend_mode(BlendMode::Blend);
        Ok(g)
    }

    /// La carte graphique a perdu ses textures : tout sera recréé à la demande.
    pub fn lost(&mut self) {
        self.cache.clear();
        if let Ok(d) = make_disc(&self.creator) {
            self.disc = d;
        }
    }

    /// Taille de la fenêtre, en pixels.
    pub fn size(&self) -> (f32, f32) {
        self.cv.output_size().map_or((960.0, 720.0), |(w, h)| (w.max(1) as f32, h.max(1) as f32))
    }
    /// Choisit le repère de dessin ; rend l'ancien, à remettre ensuite.
    pub fn view(&mut self, scale: f32, x: f32, y: f32) -> (f32, f32, f32) {
        let old = (self.scale, self.origin.0, self.origin.1);
        (self.scale, self.origin) = (scale, (x, y));
        old
    }
    /// Repère de l'interface : 720 unités sur le petit côté. Rend sa largeur et sa hauteur.
    pub fn ui_view(&mut self) -> (f32, f32) {
        let (w, h) = self.size();
        let s = w.min(h) / 720.0;
        self.view(s, 0.0, 0.0);
        (w / s, h / s)
    }
    /// Convertit un point de la fenêtre en unités de l'interface.
    pub fn to_ui(&self, x: i32, y: i32) -> (f32, f32) {
        let ((w, h), (lw, lh)) = (self.size(), self.cv.window().size());
        let s = w.min(h) / 720.0;
        (x as f32 * w / lw.max(1) as f32 / s, y as f32 * h / lh.max(1) as f32 / s)
    }

    /// Bords arrondis au pixel : deux rectangles voisins se touchent toujours sans fente.
    fn px(&self, r: R) -> Rect {
        let f = |v: f32, o: f32| (v * self.scale + o).round() as i32;
        let (x0, y0) = (f(r.x, self.origin.0), f(r.y, self.origin.1));
        let (x1, y1) = (f(r.right(), self.origin.0), f(r.bottom(), self.origin.1));
        Rect::new(x0, y0, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32)
    }

    pub fn fill(&mut self, r: R, c: u32) {
        if r.w > 0.0 && r.h > 0.0 {
            self.cv.set_draw_color(color(c));
            let _ = self.cv.fill_rect(self.px(r));
        }
    }
    pub fn clip(&mut self, r: Option<R>) {
        self.cv.set_clip_rect(r.map(|r| self.px(r)));
    }

    /// Rectangle aux coins arrondis.
    pub fn round(&mut self, r: R, radius: f32, c: u32) {
        let p = self.px(r);
        let (w, h) = (p.width() as i32, p.height() as i32);
        let k = ((radius * self.scale).round() as i32).min(w / 2).min(h / 2);
        if k < 1 {
            return self.fill(r, c);
        }
        self.cv.set_draw_color(color(c));
        let (x, y) = (p.x(), p.y());
        let mut bar = |x: i32, y: i32, w: i32, h: i32| {
            if w > 0 && h > 0 {
                let _ = self.cv.fill_rect(Rect::new(x, y, w as u32, h as u32));
            }
        };
        bar(x + k, y, w - 2 * k, k);
        bar(x, y + k, w, h - 2 * k);
        bar(x + k, y + h - k, w - 2 * k, k);
        self.disc.set_color_mod((c >> 16) as u8, (c >> 8) as u8, c as u8);
        self.disc.set_alpha_mod((c >> 24) as u8);
        let half = DISC as i32 / 2;
        for (sx, dx) in [(0, x), (half, x + w - k)] {
            for (sy, dy) in [(0, y), (half, y + h - k)] {
                let src = Rect::new(sx, sy, half as u32, half as u32);
                let _ = self.cv.copy(&self.disc, src, Rect::new(dx, dy, k as u32, k as u32));
            }
        }
    }
    pub fn circle(&mut self, x: f32, y: f32, radius: f32, c: u32) {
        self.disc.set_color_mod((c >> 16) as u8, (c >> 8) as u8, c as u8);
        self.disc.set_alpha_mod((c >> 24) as u8);
        let r = self.px(R::new(x - radius, y - radius, 2.0 * radius, 2.0 * radius));
        let _ = self.cv.copy(&self.disc, None, r);
    }
    /// Trait épais à bouts ronds.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: u32) {
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / (width / 5.0)).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            self.circle(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, width / 2.0, c);
        }
    }
    /// Triangle pointe en haut.
    pub fn triangle(&mut self, x: f32, y: f32, half: f32, h: f32, c: u32) {
        let rows = (h * self.scale).ceil().max(1.0) as i32;
        for i in 0..rows {
            let t = (i as f32 + 0.5) / rows as f32;
            self.fill(R::new(x - half * t, y + h * i as f32 / rows as f32, 2.0 * half * t, h / rows as f32), c);
        }
    }

    /// Dessin en pixels décrit par des lignes de texte ; `ink` donne la couleur de chaque signe.
    pub fn pixels(&mut self, rows: &[&str], area: R, ink: impl Fn(u8) -> u32) {
        let n = rows.len() as f32;
        let u = area.w.min(area.h) / n;
        let at = area.center(rows[0].len() as f32 * u, n * u);
        for (y, row) in rows.iter().enumerate() {
            let row = row.as_bytes();
            let mut x = 0;
            while x < row.len() {
                let start = x;
                while x < row.len() && row[x] == row[start] {
                    x += 1;
                }
                if row[start] != b'.' {
                    self.fill(R::new(at.x + start as f32 * u, at.y + y as f32 * u, (x - start) as f32 * u, u), ink(row[start]));
                }
            }
        }
    }

    // --- Texte : toutes les lettres ont la même largeur, égale à la taille ---

    pub fn text(&mut self, text: &str, x: f32, y: f32, size: f32, c: u32) {
        let real = size * self.scale;
        // Au quart de pixel près, pour ne pas remplir la mémoire de tailles presque identiques.
        let key = (real * 4.0).round().max(4.0) as u32;
        let Gfx { cv, creator, pixel, sans, cache, .. } = self;
        let mut pen = x * self.scale + self.origin.0;
        let base = y * self.scale + self.origin.1 + real;
        for ch in text.chars() {
            if ch != ' ' {
                let g = cache.entry((ch, key)).or_insert_with(|| {
                    let (font, px) = if pixel.lookup_glyph_index(ch) != 0 { (&*pixel, real) } else { (&*sans, real * 1.1) };
                    let (m, cover) = font.rasterize(ch, px);
                    let tex = (m.width > 0 && m.height > 0)
                        .then(|| {
                            sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
                            let mut t =
                                creator.create_texture_static(PixelFormatEnum::RGBA32, m.width as u32, m.height as u32).ok()?;
                            let px: Vec<u8> = cover.iter().flat_map(|a| [255, 255, 255, *a]).collect();
                            t.update(None, &px, m.width * 4).ok()?;
                            t.set_blend_mode(BlendMode::Blend);
                            Some(t)
                        })
                        .flatten();
                    Glyph { tex, x: m.xmin as f32, y: -(m.height as f32) - m.ymin as f32, w: m.width as f32, h: m.height as f32 }
                });
                if let Some(t) = &mut g.tex {
                    t.set_color_mod((c >> 16) as u8, (c >> 8) as u8, c as u8);
                    t.set_alpha_mod((c >> 24) as u8);
                    let (gx, gy) = ((pen + g.x).round() as i32, (base + g.y).round() as i32);
                    let _ = cv.copy(t, None, Rect::new(gx, gy, g.w as u32, g.h as u32));
                }
            }
            pen += real;
        }
    }
    pub fn center(&mut self, text: &str, x: f32, y: f32, size: f32, c: u32) {
        self.text(text, x - width(text, size) / 2.0, y, size, c);
    }
    pub fn right(&mut self, text: &str, x: f32, y: f32, size: f32, c: u32) {
        self.text(text, x - width(text, size), y, size, c);
    }

    // --- Images ---

    /// Texture de `w` × `h` pixels RGBA, lissée ou non.
    pub fn texture(&self, w: u32, h: u32, rgba: &[u8], smooth: bool) -> Option<Texture> {
        sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", if smooth { "1" } else { "0" });
        let mut t = self.creator.create_texture_static(PixelFormatEnum::RGBA32, w, h).ok()?;
        t.update(None, rgba, w as usize * 4).ok()?;
        t.set_blend_mode(BlendMode::Blend);
        Some(t)
    }
    pub fn streaming(&self, w: u32, h: u32, smooth: bool) -> Result<Texture, String> {
        sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", if smooth { "1" } else { "0" });
        self.creator.create_texture_streaming(PixelFormatEnum::ARGB8888, w, h).map_err(|e| e.to_string())
    }
    pub fn canvas(&self, w: u32, h: u32) -> Option<Texture> {
        sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
        self.creator.create_texture_target(PixelFormatEnum::ARGB8888, w.max(1), h.max(1)).ok()
    }
    /// Dessine dans une texture au lieu de la fenêtre, jusqu'à l'appel suivant avec `None`.
    pub fn target(&mut self, t: Option<&Texture>) {
        // SAFETY : la texture vient de ce même afficheur et vit au moins jusqu'à la fin du dessin.
        unsafe {
            sdl2::sys::SDL_SetRenderTarget(self.cv.raw(), t.map_or(std::ptr::null_mut(), |t| t.raw()));
        }
    }
    pub fn image(&mut self, t: &Texture, r: R) {
        let _ = self.cv.copy(t, None, self.px(r));
    }
}

/// Plus grand rectangle de proportions `w` × `h` dans la zone.
pub fn fit(area: R, w: f32, h: f32) -> R {
    let s = (area.w / w).min(area.h / h);
    area.center(w * s, h * s)
}
pub fn width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size
}
pub fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max.saturating_sub(3).max(1)).collect();
    head.trim_end().to_string() + "..."
}
/// Coupe un texte en lignes de `max` lettres, `lines` au plus.
pub fn wrap(text: &str, max: usize, lines: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_whitespace() {
        let last = out.last_mut().unwrap();
        if last.is_empty() {
            *last = word.to_string();
        } else if last.chars().count() + 1 + word.chars().count() <= max {
            *last += " ";
            *last += word;
        } else {
            out.push(word.to_string());
        }
    }
    if out.len() > lines {
        out.truncate(lines);
        out[lines - 1] += "...";
    }
    out.iter().map(|l| cut(l, max)).collect()
}
