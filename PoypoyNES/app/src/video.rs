//! Image du jeu et ce qui l'entoure : formats, filtre cathodique, panneaux et cadre.

use crate::config::Config;
use crate::gfx::{Gfx, DARK, R, WHITE};
use crate::pads::{Key, Model};
use crate::panels;
use crate::{App, Screen};
use nes_core::nes::*;
use sdl2::render::Texture;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Crt,
    Tv,
    GameMenu,
    Pixel,
}
pub const MODES: [Mode; 4] = [Mode::Crt, Mode::Tv, Mode::GameMenu, Mode::Pixel];

impl Mode {
    pub fn key(self) -> &'static str {
        ["crt", "43", "menu", "pixel"][self as usize]
    }
    pub fn of(cfg: &Config) -> Mode {
        MODES.into_iter().find(|m| cfg.get("affichage") == Some(m.key())).unwrap_or(Mode::GameMenu)
    }
    /// Toute l'image du jeu, sans rien couper : aux proportions d'une télé, ou en pixels bien carrés.
    pub fn picture(self, w: f32, h: f32, f: Format) -> R {
        let all = R::new(0.0, 0.0, w, h);
        let k = (w / f.w as f32).min(h / f.h as f32).floor();
        let r = if self == Mode::Pixel && k >= 1.0 {
            all.center(k * f.w as f32, k * f.h as f32)
        } else {
            crate::gfx::fit(all, f.shape, 1.0)
        };
        R::new(r.x.round(), r.y.round(), r.w.round(), r.h.round())
    }
}

/// Taille de l'image en points, et largeur sur hauteur telle qu'une télé la montre.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Format {
    pub w: usize,
    pub h: usize,
    pub shape: f32,
}
impl Format {
    pub const NES: Format = Format { w: 256, h: 240, shape: 4.0 / 3.0 };
}

/// Côté le plus étroit où un panneau reste lisible, en pixels.
const MIN_SIDE: f32 = 80.0;

pub struct Video {
    pub format: Format,
    /// Dernière image reçue, en 0xFFRRGGBB.
    pixels: Vec<u32>,
    frame: Texture,
    soft: Texture,
    crt: Vec<u8>,
    big: Option<(u32, Texture)>,
    lines: Option<(u32, Texture)>,
    panel: Option<(u32, u32, [Texture; 2])>,
    pub panel_stale: bool,
}

fn free(t: Texture) {
    // SAFETY : la texture n'est plus utilisée, et la fenêtre existe encore.
    unsafe { t.destroy() }
}

impl Video {
    pub fn new(g: &Gfx, f: Format) -> Result<Self, String> {
        Ok(Video {
            format: f,
            pixels: vec![0xFF00_0000; f.w * f.h],
            frame: g.streaming(f.w as u32, f.h as u32, false)?,
            soft: g.streaming(f.w as u32 * 2, f.h as u32, true)?,
            crt: vec![0; f.w * 2 * f.h * 4],
            big: None,
            lines: None,
            panel: None,
            panel_stale: true,
        })
    }
    pub fn targets_lost(&mut self) {
        if let Some((_, t)) = self.big.take() {
            free(t);
        }
        if let Some((_, _, t)) = self.panel.take() {
            t.into_iter().for_each(free);
        }
        self.panel_stale = true;
    }

    /// Reçoit l'image du jeu. Sa taille peut changer en cours de partie sur certaines consoles.
    pub fn upload(&mut self, g: &Gfx, f: Format, pixels: impl Iterator<Item = u32>) -> Result<(), String> {
        if (f.w, f.h) != (self.format.w, self.format.h) {
            let frame = g.streaming(f.w as u32, f.h as u32, false)?;
            let soft = g.streaming(f.w as u32 * 2, f.h as u32, true)?;
            free(std::mem::replace(&mut self.frame, frame));
            free(std::mem::replace(&mut self.soft, soft));
            self.crt = vec![0; f.w * 2 * f.h * 4];
            if let Some((_, t)) = self.big.take() {
                free(t);
            }
            if let Some((_, t)) = self.lines.take() {
                free(t);
            }
        }
        self.format = f;
        self.pixels.clear();
        self.pixels.extend(pixels);
        let _ = self.frame.with_lock(None, |buf: &mut [u8], pitch: usize| {
            for (row, line) in self.pixels.chunks_exact(f.w).zip(buf.chunks_mut(pitch)) {
                for (p, out) in row.iter().zip(line.chunks_exact_mut(4)) {
                    out.copy_from_slice(&p.to_ne_bytes());
                }
            }
        });
        Ok(())
    }
    /// Imite le câble vidéo d'époque : contours adoucis, couleurs qui bavent un peu.
    fn upload_crt(&mut self) {
        let w = self.format.w;
        let split = |c: u32| {
            let (r, g, b) = ((c >> 16 & 255) as i32, (c >> 8 & 255) as i32, (c & 255) as i32);
            let y = (77 * r + 150 * g + 29 * b) >> 8;
            [y, r - y, b - y]
        };
        let mut line = vec![[0i32; 3]; w + 6];
        for (row, out) in self.pixels.chunks_exact(w).zip(self.crt.chunks_exact_mut(w * 8)) {
            for (i, l) in line.iter_mut().enumerate() {
                *l = split(row[i.saturating_sub(3).min(w - 1)]);
            }
            for x in 0..w {
                let at = &line[x..x + 7];
                let chroma = |k: usize| (at[1][k] + 2 * at[2][k] + 2 * at[3][k] + 2 * at[4][k] + at[5][k]) / 8;
                let (cr, cb) = (chroma(1), chroma(2));
                for half in 0..2 {
                    let side = if half == 0 { at[2][0] } else { at[4][0] };
                    let y = (5 * at[3][0] + 3 * side) / 8;
                    let (r, b) = (y + cr, y + cb);
                    let g = y - (77 * cr + 29 * cb) / 150;
                    let c = [r, g, b].map(|v| v.clamp(0, 255) as u32);
                    let px = 0xFF00_0000 | c[0] << 16 | c[1] << 8 | c[2];
                    let o = (x * 2 + half) * 4;
                    out[o..o + 4].copy_from_slice(&px.to_ne_bytes());
                }
            }
        }
        let _ = self.soft.update(None, &self.crt, w * 8);
    }

    /// Agrandit d'abord d'un facteur entier sans lisser, puis ajuste à la taille finale :
    /// les pixels restent nets et tous de la même largeur.
    fn draw_sharp(&mut self, g: &mut Gfx, dest: R) {
        let (fw, fh) = (self.format.w as u32, self.format.h as u32);
        let k = (dest.h / fh as f32).ceil().clamp(1.0, 8.0) as u32;
        if self.big.as_ref().map(|b| b.0) != Some(k) {
            if let Some((_, t)) = self.big.take() {
                free(t);
            }
            self.big = g.canvas(fw * k, fh * k).map(|t| (k, t));
        }
        let old = g.view(1.0, 0.0, 0.0);
        match &self.big {
            Some((_, big)) => {
                g.target(Some(big));
                g.image(&self.frame, R::new(0.0, 0.0, (fw * k) as f32, (fh * k) as f32));
                g.target(None);
                g.image(big, dest);
            }
            None => g.image(&self.frame, dest),
        }
        g.view(old.0, old.1, old.2);
    }
    fn draw_crt(&mut self, g: &mut Gfx, dest: R) {
        g.image(&self.soft, dest);
        let h = dest.h as u32;
        if h < self.format.h as u32 * 2 {
            return; // trop petit : les lignes feraient des vagues
        }
        if self.lines.as_ref().map(|l| l.0) != Some(h) {
            if let Some((_, t)) = self.lines.take() {
                free(t);
            }
            let px: Vec<u8> = (0..h)
                .flat_map(|y| {
                    let at = (y as f32 + 0.5) / h as f32 * self.format.h as f32;
                    let dark = 0.5 + 0.5 * (at.fract() * std::f32::consts::TAU).cos();
                    [0, 0, 0, (dark * 75.0) as u8]
                })
                .collect();
            self.lines = g.texture(1, h, &px, false).map(|t| (h, t));
        }
        if let Some((_, t)) = &self.lines {
            g.image(t, dest);
        }
    }
}

/// Boutons de la console, à leur place sur une image de manette.
fn lit(b: u32) -> u32 {
    let all = [
        (BTN_UP, Key::Up),
        (BTN_DOWN, Key::Down),
        (BTN_LEFT, Key::Left),
        (BTN_RIGHT, Key::Right),
        (BTN_A, Key::East),
        (BTN_B, Key::South),
        (BTN_SELECT, Key::Select),
        (BTN_START, Key::Start),
    ];
    all.iter().filter(|k| b & k.0 as u32 != 0).map(|k| k.1.bit()).sum()
}

impl App {
    pub(crate) fn draw_game(&mut self) {
        let (w, h) = self.g.size();
        self.g.view(1.0, 0.0, 0.0);
        let mode = Mode::of(&self.cfg);
        let game = mode.picture(w, h, self.video.format);
        let side = game.x;

        // Manettes à l'écran : en bas des côtés, ou sur l'image si elle prend toute la largeur.
        let shown = self.shown_pads();
        let pad_w = if side >= MIN_SIDE { (side * 0.86).min(h * 0.34) } else { w * 0.17 };
        let pad_h = pad_w * 0.62;
        let rows = shown.iter().map(|p| p.0 / 2 + 1).max().unwrap_or(0) as f32;
        let kept = if side >= MIN_SIDE { rows * pad_h } else { 0.0 };

        let menu = mode == Mode::GameMenu && self.panel_on && self.panel.is_some() && side >= MIN_SIDE;
        if menu {
            self.draw_panels(side, h, kept);
        } else if side >= 40.0 && self.cfg.flag("cadre", true) {
            draw_frame(&mut self.g, w, h, game, self.buttons[0]);
        }

        if mode == Mode::Crt {
            self.video.upload_crt();
            self.video.draw_crt(&mut self.g, game);
        } else {
            self.video.draw_sharp(&mut self.g, game);
        }

        for (player, model, lit) in shown {
            let left = player % 2 == 0;
            let x = match (left, side >= MIN_SIDE) {
                (true, true) => (side - pad_w) / 2.0,
                (false, true) => w - (side + pad_w) / 2.0,
                (true, false) => 8.0,
                (false, false) => w - pad_w - 8.0,
            };
            let y = h - pad_h * (rows - (player / 2) as f32);
            let area = R::new(x, y, pad_w, pad_h * 0.94);
            let r = self.pads.draw(&mut self.g, model, lit, area);
            let k = pad_w * 0.075;
            let tag = R::new(r.x, r.y - k * 0.5, k * 3.2, k * 1.8);
            self.g.round(tag, k * 0.4, DARK);
            self.g.center(&format!("J{}", player + 1), tag.cx(), tag.cy() - k * 0.5, k, WHITE);
        }

        if self.cfg.flag("speedrun", false) {
            if let Some(r) = &self.run {
                // Repère de l'image du jeu, aux pixels bien carrés pour garder des lettres droites.
                let k = game.h / Format::NES.h as f32;
                self.g.view(k, game.right() - Format::NES.w as f32 * k, game.y);
                r.draw(&mut self.g);
            }
        }
    }

    /// (joueur, image, boutons allumés) des manettes à montrer pendant le jeu.
    fn shown_pads(&self) -> Vec<(usize, Model, u32)> {
        if !self.cfg.flag("manettes_ecran", false) || self.screen != Screen::Playing {
            return Vec::new();
        }
        let mut all: Vec<_> = self.input.pads.iter().map(|p| (p.player, p.model, p.lit)).collect();
        match all.iter_mut().find(|p| p.0 == 0) {
            Some(p) if p.2 == 0 => p.2 = lit(self.buttons[0]),
            Some(_) => {}
            None => all.push((0, Model::Nes, lit(self.buttons[0]))), // clavier
        }
        all
    }

    fn draw_panels(&mut self, side: f32, h: f32, kept: f32) {
        const BORDER: f32 = 4.0;
        let Some(p) = &mut self.panel else { return };
        let g = &mut self.g;
        let size = (side as u32, (h - kept).max(1.0) as u32);
        let v = &mut self.video;
        if v.panel.as_ref().map(|p| (p.0, p.1)) != Some(size) {
            if let Some((_, _, t)) = v.panel.take() {
                t.into_iter().for_each(free);
            }
            v.panel = g.canvas(size.0, size.1).zip(g.canvas(size.0, size.1)).map(|(a, b)| (size.0, size.1, [a, b]));
            v.panel_stale = true;
        }
        let Some((_, _, tex)) = &v.panel else { return };
        let (tw, th) = (size.0 as f32, size.1 as f32);
        if std::mem::take(&mut v.panel_stale) {
            let k = ((tw - 2.0 * BORDER) / panels::WIDTH).min(th / p.height());
            let x = (tw - BORDER - panels::WIDTH * k) / 2.0;
            let y = (th - p.height() * k) / 2.0;
            for (i, t) in tex.iter().enumerate() {
                g.target(Some(t));
                g.view(1.0, 0.0, 0.0);
                g.fill(R::new(0.0, 0.0, tw, th), 0xFF26_262A);
                g.view(k, if i == 0 { x } else { x + BORDER }, y);
                if i == 0 { p.left(g) } else { p.right(g) }
            }
            g.target(None);
            g.view(1.0, 0.0, 0.0);
        }
        let w = g.size().0;
        for x in [0.0, w - side] {
            g.fill(R::new(x, 0.0, side, h), 0xFF26_262A);
        }
        g.image(&tex[0], R::new(0.0, 0.0, tw, th));
        g.image(&tex[1], R::new(w - side, 0.0, tw, th));
        for x in [side - BORDER, w - side] {
            g.fill(R::new(x, 0.0, BORDER, h), 0xFF9C_1218);
        }
    }
}

/// Cadre en forme de manette : la croix et les boutons s'allument quand le joueur appuie.
fn draw_frame(g: &mut Gfx, w: f32, h: f32, game: R, b: u32) {
    const GROOVE: u32 = 0xFF1B_1B1E;
    const LIGHT: u32 = 0xFF3A_3A40;
    const RED: u32 = 0xFF9C_1218;
    const BACK: u32 = 0xFF26_262A;
    let on = |bit: u8, yes: u32, no: u32| if b & bit as u32 != 0 { yes } else { no };
    g.fill(R::new(0.0, 0.0, w, h), BACK);
    let unit = h / 100.0;
    for i in 0..6 {
        let d = i as f32 * 2.4;
        g.fill(R::new(0.0, unit * (4.0 + d), w, unit), GROOVE);
        g.fill(R::new(0.0, h - unit * (5.0 + d), w, unit), GROOVE);
    }
    let border = (unit * 1.2).min(game.x / 6.0);
    g.fill(R::new(game.x - border * 2.0, 0.0, game.w + border * 4.0, h), RED);
    g.fill(R::new(game.x - border * 1.4, 0.0, game.w + border * 2.8, h), 0xFF00_0000);

    let free = game.x - border * 2.0;
    let (x, y, size) = (free / 2.0, h / 2.0, free * 0.62);
    let third = size / 3.0;
    g.circle(x, y, size * 0.68, GROOVE);
    g.round(R::new(x - size / 2.0, y - third / 2.0, size, third), 4.0, LIGHT);
    g.round(R::new(x - third / 2.0, y - size / 2.0, third, size), 4.0, LIGHT);
    for (bit, dx, dy) in [(BTN_UP, 0.0, -1.0), (BTN_DOWN, 0.0, 1.0), (BTN_LEFT, -1.0, 0.0), (BTN_RIGHT, 1.0, 0.0)] {
        if b & bit as u32 != 0 {
            g.round(R::new(x + (dx - 0.5) * third, y + (dy - 0.5) * third, third, third), 4.0, 0xFF6A_6A74);
        }
    }
    g.circle(x, y, third * 0.3, BACK);

    let size = free * 0.36;
    for (bit, d) in [(BTN_B, -1.0), (BTN_A, 1.0)] {
        let (x, y) = (w - free / 2.0 + d * size * 0.62, h / 2.0 - d * size * 0.62);
        g.round(R::new(x - size * 0.66, y - size * 0.66, size * 1.32, size * 1.32), size * 0.2, GROOVE);
        g.circle(x, y, size / 2.0, RED);
        g.circle(x - size * 0.04, y - size * 0.05, size * 0.4, on(bit, 0xFFFF_5A50, 0xFFC4_161C));
    }
}
