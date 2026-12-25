//! Chronomètre automatique de Super Mario Bros., le même que dans Mesen Poypoy.
//!
//! Départ quand la partie commence, un temps à chaque drapeau, hache ou zone de
//! passage, arrêt à la hache du château 8-4. Le meilleur parcours est gardé par jeu.

use crate::config;
use crate::gfx::{Gfx, R};
use crate::journal::log;
use nes_core::Nes;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
struct Snap {
    /// 0 = titre, 1 = en jeu, 2 = victoire, 3 = perdu.
    mode: u8,
    world: u8,
    level: u8,
    /// 4 = glisse le long du drapeau.
    engine: u8,
}

pub struct Speedrun {
    file: PathBuf,
    fps: f64,
    prev: Option<Snap>,
    running: bool,
    finished: bool,
    split_done: bool,
    frames: u32,
    splits: Vec<(String, u32)>,
    best: Vec<(String, u32)>,
}

impl Speedrun {
    /// `None` si le jeu n'est pas Super Mario Bros.
    pub fn new(nes: &Nes, title: &str, id: u32, dir: &Path) -> Option<Self> {
        let n = title.to_lowercase();
        let other = ["bros. 2", "bros 2", "bros. 3", "bros 3", "lost levels", "smb2", "smb3"];
        let named = n.contains("super mario bros") || n.starts_with("smb");
        if nes.cart.board.prg_len() != 0x8000 || !named || other.iter().any(|o| n.contains(o)) {
            return None;
        }
        let file = dir.join("Speedrun").join(format!("{id:08X}.txt"));
        let best = fs::read_to_string(&file).unwrap_or_default();
        let best = best.lines().filter_map(|l| l.split_once(' ')).filter_map(|(a, b)| Some((a.into(), b.parse().ok()?))).collect();
        Some(Speedrun {
            file,
            fps: nes.region.fps(),
            prev: None,
            running: false,
            finished: false,
            split_done: false,
            frames: 0,
            splits: Vec::new(),
            best,
        })
    }
    pub fn reset(&mut self) {
        self.prev = None;
        self.running = false;
        self.finished = false;
        self.split_done = false;
        self.frames = 0;
        self.splits.clear();
    }
    /// Après une reprise de sauvegarde : aucun changement n'est compté comme un temps.
    pub fn resync(&mut self) {
        self.prev = None;
    }

    /// À appeler après chaque image. Rend un message à la fin du parcours.
    pub fn frame(&mut self, nes: &Nes) -> Option<String> {
        let ram = nes.ram();
        self.fps = nes.region.fps();
        self.step(Snap { mode: ram[0x770], world: ram[0x75F], level: ram[0x75C], engine: ram[0x0E] })
    }
    fn step(&mut self, cur: Snap) -> Option<String> {
        let mut message = None;
        if let Some(prev) = self.prev {
            let new_level = prev.world != cur.world || prev.level != cur.level;
            let name = |s: Snap| format!("{}-{}", s.world as u32 + 1, s.level as u32 + 1);
            if prev.mode == 0 && cur.mode == 1 {
                self.reset();
                self.running = true;
            } else if prev.mode != 0 && cur.mode == 0 {
                if !self.finished {
                    self.reset();
                }
            } else if self.running && prev.mode == 1 && cur.mode == 2 && cur.world == 7 {
                self.splits.push((name(cur), self.frames));
                self.running = false;
                self.finished = true;
                message = Some(self.finish());
            } else if self.running && (prev.mode == 1 && cur.mode == 2 || prev.engine != 4 && cur.engine == 4) {
                self.splits.push((name(prev), self.frames));
                self.split_done = true;
            } else if self.running && new_level && !self.split_done {
                self.splits.push((name(prev) + "w", self.frames));
            }
            if new_level {
                self.split_done = false;
            }
        }
        self.frames += self.running as u32;
        self.prev = Some(cur);
        message
    }
    fn finish(&mut self) -> String {
        let record = self.best.last().is_none_or(|b| self.frames < b.1);
        let time = clock(self.frames, self.fps);
        log(format!("Speedrun terminé en {time}{}", if record { ", record" } else { "" }));
        if record {
            self.best = self.splits.clone();
            let text: String = self.best.iter().map(|(n, f)| format!("{n} {f}\n")).collect();
            if let Err(e) = config::write_safely(&self.file, text.as_bytes()) {
                log(format!("Record non enregistré : {e}"));
            }
        }
        format!("Speedrun {time}{}", if record { " - PB!" } else { "" })
    }

    /// En bas à droite, dans le repère de l'image du jeu (256 × 240).
    pub fn draw(&self, g: &mut Gfx) {
        const SHOWN: usize = 4;
        let first = self.splits.len().saturating_sub(SHOWN);
        let rows = (self.splits.len() - first) as f32;
        let h = 6.0 + (rows + 1.0) * 10.0;
        let r = R::new(256.0 - 90.0, 240.0 - h - 4.0, 86.0, h);
        g.fill(r, 0xA000_0000);
        for (i, (name, at)) in self.splits.iter().enumerate().skip(first) {
            let y = r.y + 4.0 + (i - first) as f32 * 10.0;
            let (text, ink) = match self.best.get(i) {
                Some(b) => {
                    let d = *at as f64 - b.1 as f64;
                    (format!("{:+.2}", d / self.fps), if d <= 0.0 { 0xFF40_FF40 } else { 0xFFFF_5050 })
                }
                None => (clock(*at, self.fps), 0xFFFF_FFFF),
            };
            g.text(name, r.x + 4.0, y, 6.0, 0xFFA0_A0A0);
            g.right(&text, r.right() - 4.0, y, 6.0, ink);
        }
        let ink = if self.finished { 0xFFFF_D040 } else if self.running { 0xFFFF_FFFF } else { 0xFFA0_A0A0 };
        g.right(&clock(self.frames, self.fps), r.right() - 4.0, r.y + 4.0 + rows * 10.0, 7.0, ink);
    }
}

fn clock(frames: u32, fps: f64) -> String {
    let cs = (frames as f64 / fps * 100.0).round() as u64;
    let (h, m, s, c) = (cs / 360_000, cs / 6_000 % 60, cs / 100 % 60, cs % 100);
    if h > 0 { format!("{h}:{m:02}:{s:02}.{c:02}") } else { format!("{m}:{s:02}.{c:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(mode: u8, world: u8, level: u8, engine: u8) -> Snap {
        Snap { mode, world, level, engine }
    }

    #[test]
    fn parcours_avec_passage_secret() {
        let dir = std::env::temp_dir().join(format!("poypoynes-essai-{}", std::process::id()));
        let mut s = Speedrun {
            file: dir.join("a.txt"), fps: 60.0, prev: None, running: false, finished: false,
            split_done: false, frames: 0, splits: vec![], best: vec![],
        };
        s.step(snap(0, 0, 0, 0));
        for _ in 0..60 {
            s.step(snap(1, 0, 0, 8));
        }
        s.step(snap(1, 0, 0, 4));
        s.step(snap(1, 0, 0, 5));
        s.step(snap(1, 0, 1, 8)); // 1-2 : le drapeau a déjà compté
        s.step(snap(1, 3, 0, 8)); // passage vers le monde 4
        s.step(snap(1, 7, 3, 8));
        let end = s.step(snap(2, 7, 3, 8));
        let names: Vec<&str> = s.splits.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["1-1", "1-2w", "4-1w", "8-4"]);
        assert_eq!(end.unwrap(), "Speedrun 0:01.08 - PB!");
        assert!(fs::read_to_string(&s.file).unwrap().starts_with("1-1 60\n"));
        let _ = fs::remove_dir_all(dir);
    }
}
