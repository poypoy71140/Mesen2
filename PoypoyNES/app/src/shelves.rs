//! Rayons de l'accueil : une console par rayon, et les favoris de toutes les consoles.

use crate::config;
use crate::game::Console;
use crate::gfx::{Gfx, DARK, R, RED, WHITE};
use crate::lang::t;
use crate::library::Entry;
use consoles::System;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shelf {
    Favourites,
    Of(Console),
}
impl Shelf {
    pub fn name(self) -> &'static str {
        match self {
            Shelf::Favourites => t("Favoris", "Favourites"),
            Shelf::Of(c) => c.name(),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Shelf::Favourites => "favoris",
            Shelf::Of(c) => c.key(),
        }
    }
    pub fn from_key(k: &str) -> Option<Shelf> {
        if k == "favoris" { Some(Shelf::Favourites) } else { Console::from_key(k).map(Shelf::Of) }
    }
}

/// Jeux préférés, dans un fichier lisible : une ligne « console|nom du jeu » chacun. Le nom
/// suffit : un jeu déplacé dans un autre dossier reste un favori.
#[derive(Default)]
pub struct Favourites {
    file: PathBuf,
    names: BTreeSet<String>,
}
impl Favourites {
    pub fn open(dir: &Path) -> Self {
        let file = dir.join("Favoris.txt");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let names = text.lines().map(str::trim).filter(|l| l.contains('|')).map(str::to_string).collect();
        Favourites { file, names }
    }
    fn line(e: &Entry) -> String {
        format!("{}|{}", e.console.key(), e.name)
    }
    pub fn has(&self, e: &Entry) -> bool {
        self.names.contains(&Self::line(e))
    }
    /// Ajoute ou retire ; rend vrai si le jeu est maintenant un favori.
    pub fn toggle(&mut self, e: &Entry) -> std::io::Result<bool> {
        let line = Self::line(e);
        let on = !self.names.remove(&line);
        if on {
            self.names.insert(line);
        }
        let text: String = self.names.iter().map(|n| format!("{n}\r\n")).collect();
        config::write_safely(&self.file, text.as_bytes()).map(|()| on)
    }
}

const STAR: [&str; 12] = [
    ".....##.....",
    ".....##.....",
    "....####....",
    "....####....",
    "############",
    "############",
    ".##########.",
    "..########..",
    "..########..",
    ".####..####.",
    ".###....###.",
    ".#........#.",
];
pub const GOLD: u32 = 0xFFF0_B030;

pub fn star(g: &mut Gfx, area: R) {
    g.pixels(&STAR, area.shift(area.w * 0.05, area.h * 0.05), |_| DARK);
    g.pixels(&STAR, area, |_| GOLD);
}

/// Dessin simplifié de la console : aucun logo, aucune photo.
pub fn draw(g: &mut Gfx, shelf: Shelf, area: R) {
    const BLACK: u32 = 0xFF26_262C;
    const COAL: u32 = 0xFF3A_3A42;
    const LIGHT: u32 = 0xFFD8_D6D2;
    const MID: u32 = 0xFFA9_A7A4;
    const GLASS: u32 = 0xFF8F_B7A8;
    let u = area.w.min(area.h) / 100.0;
    let a = area.center(100.0 * u, 100.0 * u);
    // Repère de 100 sur 100.
    let mut b = |x: f32, y: f32, w: f32, h: f32, radius: f32, c: u32| g.round(R::new(a.x + x * u, a.y + y * u, w * u, h * u), radius * u, c);
    // Manette à deux boutons ou plus : croix à gauche, boutons à droite.
    let pad = |b: &mut dyn FnMut(f32, f32, f32, f32, f32, u32), body: u32, cross: u32, buttons: &[(f32, f32, u32)]| {
        b(18.0, 66.0, 64.0, 26.0, 6.0, body);
        b(24.0, 76.5, 16.0, 5.0, 0.0, cross);
        b(29.5, 71.0, 5.0, 16.0, 0.0, cross);
        for (x, y, c) in buttons {
            b(*x, *y, 7.0, 7.0, 3.5, *c);
        }
    };
    let console = match shelf {
        Shelf::Favourites => return star(g, area.center(72.0 * u, 72.0 * u)),
        Shelf::Of(c) => c,
    };
    match console {
        Console::Nes => {
            b(8.0, 12.0, 84.0, 22.0, 2.0, LIGHT);
            b(12.0, 34.0, 76.0, 18.0, 1.0, MID);
            b(8.0, 30.0, 84.0, 4.0, 0.0, BLACK);
            b(14.0, 16.0, 46.0, 12.0, 0.0, 0xFFC4_C2BE);
            b(16.0, 40.0, 10.0, 5.0, 0.0, RED);
            b(29.0, 40.0, 10.0, 5.0, 0.0, BLACK);
            b(66.0, 39.0, 7.0, 8.0, 0.0, BLACK);
            b(77.0, 39.0, 7.0, 8.0, 0.0, BLACK);
            pad(&mut b, LIGHT, BLACK, &[(58.0, 76.0, RED), (69.0, 76.0, RED)]);
        }
        Console::Other(s) => match s {
            System::MasterSystem => {
                b(6.0, 16.0, 88.0, 36.0, 3.0, BLACK);
                b(6.0, 22.0, 88.0, 3.0, 0.0, RED);
                b(30.0, 29.0, 40.0, 5.0, 0.0, 0xFF10_1014);
                for i in 0..5 {
                    b(12.0 + i as f32 * 5.0, 40.0, 3.0, 7.0, 0.0, RED);
                }
                b(74.0, 39.0, 12.0, 7.0, 1.0, COAL);
                pad(&mut b, BLACK, MID, &[(58.0, 76.0, MID), (69.0, 76.0, MID)]);
            }
            System::Sg1000 => {
                b(8.0, 16.0, 84.0, 36.0, 3.0, LIGHT);
                b(8.0, 16.0, 84.0, 10.0, 3.0, 0xFF2F_5DA8);
                b(30.0, 33.0, 40.0, 5.0, 0.0, BLACK);
                b(14.0, 43.0, 12.0, 5.0, 0.0, RED);
                pad(&mut b, LIGHT, 0xFF2F_5DA8, &[(58.0, 76.0, RED), (69.0, 76.0, RED)]);
            }
            System::MegaDrive | System::Sega32X => {
                b(6.0, 18.0, 88.0, 38.0, 6.0, BLACK);
                b(26.0, 14.0, 48.0, 40.0, 20.0, COAL);
                b(30.0, 18.0, 40.0, 32.0, 16.0, 0xFF1A_1A1E);
                b(36.0, 31.0, 28.0, 5.0, 0.0, MID);
                b(12.0, 46.0, 8.0, 4.0, 0.0, RED);
                b(80.0, 46.0, 8.0, 4.0, 0.0, 0xFF3C_6FD0);
                if s == System::Sega32X {
                    b(28.0, 8.0, 44.0, 22.0, 9.0, 0xFF52_525C);
                    b(36.0, 14.0, 28.0, 4.0, 0.0, BLACK);
                    b(32.0, 24.0, 36.0, 3.0, 0.0, GOLD);
                }
                pad(&mut b, BLACK, MID, &[(54.0, 80.0, MID), (63.0, 77.0, MID), (72.0, 74.0, MID)]);
            }
            System::MegaCd | System::PcEngineCd => {
                let sega = s == System::MegaCd;
                let (body, top) = if sega { (BLACK, COAL) } else { (0xFFEC_EAE4, LIGHT) };
                b(6.0, 20.0, 88.0, 42.0, 4.0, body);
                b(6.0, 50.0, 88.0, 3.0, 0.0, if sega { RED } else { 0xFFE0_7A2E });
                b(30.0, 22.0, 56.0, 26.0, 3.0, top);
                // Le disque.
                b(28.0, 38.0, 56.0, 56.0, 28.0, 0xFF9F_B4C8);
                b(34.0, 44.0, 44.0, 44.0, 22.0, 0xFFC8_D6E2);
                b(46.0, 56.0, 20.0, 20.0, 10.0, 0xFF9F_B4C8);
                b(51.0, 61.0, 10.0, 10.0, 5.0, WHITE);
            }
            System::Snes => {
                b(8.0, 18.0, 84.0, 36.0, 4.0, LIGHT);
                b(26.0, 12.0, 48.0, 26.0, 4.0, 0xFFC4_C2C8);
                b(34.0, 22.0, 32.0, 5.0, 0.0, BLACK);
                b(20.0, 42.0, 12.0, 6.0, 1.0, 0xFF6E_6E7C);
                b(68.0, 42.0, 12.0, 6.0, 1.0, 0xFF6E_6E7C);
                let colors = [(67.0, 69.5, 0xFF3C_6FD0), (60.0, 75.5, 0xFF3C_9E54), (74.0, 75.5, RED), (67.0, 81.5, GOLD)];
                pad(&mut b, LIGHT, BLACK, &colors);
            }
            System::GameBoy | System::GameBoyColor => {
                let color = s == System::GameBoyColor;
                let body = if color { 0xFF7A_4BA3 } else { LIGHT };
                b(24.0, 4.0, 52.0, 92.0, 6.0, body);
                b(29.0, 10.0, 42.0, 36.0, 3.0, if color { BLACK } else { 0xFF6A_6A78 });
                b(35.0, 14.0, 30.0, 27.0, 0.0, if color { 0xFFBF_D8E8 } else { 0xFF9B_BC0F });
                if color {
                    b(39.0, 32.0, 22.0, 5.0, 0.0, 0xFF3C_9E54);
                    b(47.0, 20.0, 6.0, 9.0, 0.0, RED);
                } else {
                    b(39.0, 32.0, 22.0, 5.0, 0.0, 0xFF30_6230);
                    b(47.0, 20.0, 6.0, 9.0, 0.0, 0xFF0F_380F);
                }
                b(30.0, 62.0, 16.0, 5.0, 0.0, BLACK);
                b(35.5, 56.5, 5.0, 16.0, 0.0, BLACK);
                let button = if color { BLACK } else { 0xFFA0_2860 };
                b(61.0, 57.0, 8.0, 8.0, 4.0, button);
                b(52.0, 63.0, 8.0, 8.0, 4.0, button);
                b(38.0, 82.0, 9.0, 3.0, 1.0, 0xFF6A_6A78);
                b(50.0, 82.0, 9.0, 3.0, 1.0, 0xFF6A_6A78);
            }
            System::GameBoyAdvance | System::GameGear => {
                let sega = s == System::GameGear;
                b(3.0, 26.0, 94.0, 50.0, if sega { 8.0 } else { 16.0 }, if sega { BLACK } else { 0xFF4A_4C9E });
                if !sega {
                    b(6.0, 24.0, 16.0, 6.0, 2.0, MID);
                    b(78.0, 24.0, 16.0, 6.0, 2.0, MID);
                }
                b(27.0, 31.0, 46.0, 38.0, 3.0, if sega { COAL } else { BLACK });
                b(31.0, 35.0, 38.0, 29.0, 0.0, if sega { GLASS } else { 0xFFBF_D8E8 });
                b(31.0, 56.0, 38.0, 8.0, 0.0, 0xFF3C_9E54);
                b(46.0, 44.0, 7.0, 12.0, 0.0, RED);
                let ink = if sega { MID } else { LIGHT };
                b(8.0, 45.0, 15.0, 5.0, 0.0, ink);
                b(13.0, 40.0, 5.0, 15.0, 0.0, ink);
                b(84.0, 40.0, 8.0, 8.0, 4.0, ink);
                b(76.5, 47.0, 8.0, 8.0, 4.0, ink);
            }
            System::PcEngine => {
                b(26.0, 8.0, 48.0, 46.0, 4.0, 0xFFEC_EAE4);
                b(26.0, 40.0, 48.0, 5.0, 0.0, 0xFFE0_7A2E);
                b(34.0, 16.0, 32.0, 14.0, 1.0, LIGHT);
                b(37.0, 26.0, 26.0, 4.0, 0.0, BLACK);
                b(31.0, 47.0, 6.0, 5.0, 1.0, MID);
                pad(&mut b, 0xFFEC_EAE4, BLACK, &[(58.0, 76.0, MID), (69.0, 76.0, MID)]);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favoris_gardes() {
        let dir = std::env::temp_dir().join(format!("consoles-poypoy-favoris-{}", std::process::id()));
        let e = |console| Entry {
            name: "Le même (USA)".into(), title: String::new(), folder: String::new(), path: PathBuf::new(), console, cover: None, saves: None,
        };
        let (nes, md) = (e(Console::Nes), e(Console::Other(System::MegaDrive)));
        let mut f = Favourites::open(&dir);
        assert!(f.toggle(&md).unwrap());
        let mut f = Favourites::open(&dir);
        assert!(f.has(&md) && !f.has(&nes), "chaque console a ses favoris");
        assert!(!f.toggle(&md).unwrap());
        assert!(!Favourites::open(&dir).has(&md));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
