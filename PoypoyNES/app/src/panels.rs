//! Panneaux de chaque côté de l'image : inventaire de Zelda, niveaux de Super Mario
//! Bros., carte et morts de Super Mario Bros. 3.
//!
//! Tout vient de la mémoire du jeu en cours, y compris les dessins : rien n'est fourni.
//! Règle : ne jamais montrer un indice que le jeu lui-même ne donne pas.

use crate::config::Config;
use crate::gfx::{Gfx, Picture, R, SLOT, WHITE};
use crate::lang::t;
use crate::zelda_map::DungeonMap;
use nes_core::Nes;
use std::collections::VecDeque;
use std::time::Instant;

pub const WIDTH: f32 = 240.0;
const RED: u32 = 0xFFD8_282E;
const GRAY: u32 = 0xFFA5_A3A0;
const OFF: u32 = 0xFF30_3036;
const GREEN: u32 = 0xFF43_B049;
const YELLOW: u32 = 0xFFF0_B030;
const BLACK: u32 = 0xFF10_1012;

pub trait Panel {
    fn height(&self) -> f32;
    /// Lit la mémoire du jeu ; faux quand il n'y a rien à montrer (écran titre).
    fn update(&mut self, nes: &Nes, pal: &[u32; 512], cfg: &mut Config) -> bool;
    fn left(&mut self, g: &mut Gfx);
    fn right(&mut self, g: &mut Gfx);
    fn animated(&self) -> bool {
        false
    }
    fn free(&mut self) {}
}

/// Panneau adapté au jeu, s'il y en a un.
pub fn find(title: &str, id: u32) -> Option<Box<dyn Panel>> {
    let low = title.to_lowercase();
    let zelda2 = ["zelda ii", "zelda 2", "zelda2", "zelda - ii", "adventure of link", "link no bouken"];
    if low.contains("zelda") {
        return (!zelda2.iter().any(|n| low.contains(n))).then(|| Box::new(Zelda::default()) as Box<dyn Panel>);
    }
    let n: String = low.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '(').collect();
    let after = |names: &[&str]| {
        names.iter().find_map(|k| n.find(k).map(|i| &n[i + k.len()..])).or_else(|| n.strip_prefix("smb"))
    };
    if after(&["supermariobros", "supermariobrothers", "supermario"]).is_some_and(|r| r.starts_with('3') || r.starts_with("iii")) {
        return Some(Box::new(Smb3::new(id)));
    }
    let rest = after(&["supermariobros", "supermariobrothers"])?;
    let other = ["2", "3", "ii", "thelost", "lost"].iter().any(|k| rest.starts_with(k));
    (!other && !n.contains("duckhunt") && !n.contains("lostlevels")).then(|| Box::new(Smb::new(id)) as Box<dyn Panel>)
}

fn check_row(g: &mut Gfx, row: R, label: &str, size: f32, current: bool, checked: bool) {
    if current {
        g.round(row, 6.0, RED);
    }
    let ink = if current || checked { WHITE } else { GRAY };
    let b = R::new(row.right() - 48.0, row.cy() - 14.0, 28.0, 28.0);
    g.center(label, (row.x + b.x) / 2.0, row.cy() - size / 2.0, size, ink);
    g.round(b, 3.0, ink);
    g.round(b.inflate(-3.0), 1.0, SLOT);
    if checked {
        let mid = (b.x + 12.0, b.bottom() - 6.0);
        g.line((b.x + 5.0, b.y + 14.0), mid, 6.0, GREEN);
        g.line(mid, (b.right() + 2.0, b.y - 1.0), 6.0, GREEN);
    }
}

// --- Dessins du jeu ---

/// Un ou deux sprites 8 × 16 lus dans la mémoire graphique (numéros de couleur 0 à 3).
#[derive(Clone)]
pub struct Sprite {
    px: Vec<[u8; 16]>, // colonnes
}

impl Sprite {
    const BYTES: usize = 32;

    fn half(&mut self, data: &[u8], at: usize, flipped: bool) {
        for x in 0..8 {
            let bit = if flipped { x } else { 7 - x };
            self.px.push(std::array::from_fn(|y| {
                let row = at + y / 8 * 16 + y % 8;
                let get = |i: usize| data.get(i).map_or(0, |b| b >> bit & 1);
                get(row) | get(row + 8) << 1
            }));
        }
    }
    /// `mirrored` : moitié gauche d'un dessin symétrique de 16 × 16.
    fn new(data: &[u8], at: usize, mirrored: bool, flipped: bool) -> Sprite {
        let mut s = Sprite { px: Vec::new() };
        s.half(data, at, flipped);
        if mirrored {
            s.half(data, at, !flipped);
        }
        s
    }
    fn pair(data: &[u8], left: usize, right: usize) -> Sprite {
        let mut s = Sprite { px: Vec::new() };
        s.half(data, left, false);
        s.half(data, right, false);
        s
    }

    /// Partie visible.
    fn content(&self) -> R {
        let used = |(x, y): &(usize, usize)| self.px[*x][*y] != 0;
        let all: Vec<_> = (0..self.px.len()).flat_map(|x| (0..16).map(move |y| (x, y))).filter(used).collect();
        let (Some(x0), Some(x1)) = (all.iter().map(|p| p.0).min(), all.iter().map(|p| p.0).max()) else {
            return R::new(self.px.len() as f32 / 2.0, 8.0, 0.0, 0.0);
        };
        let (y0, y1) = (all.iter().map(|p| p.1).min().unwrap_or(0), all.iter().map(|p| p.1).max().unwrap_or(0));
        R::new(x0 as f32, y0 as f32, (x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32)
    }
    /// Un pixel de la console est plus large que haut quand l'image est en 4/3.
    const RATIO: f32 = 1.25;

    pub fn draw(&self, g: &mut Gfx, area: R, ink: [u32; 3], outline: Option<u32>, center_content: bool) {
        let h = (area.h / 16.0).min(area.w / (16.0 * Self::RATIO));
        let w = h * Self::RATIO;
        let c = self.content();
        let (cx, cy) = if center_content { (c.cx(), c.cy()) } else { (self.px.len() as f32 / 2.0, 8.0) };
        let (x, y) = (area.cx() - cx * w, area.cy() - cy * h);
        if let Some(o) = outline {
            self.runs(|r, _| g.fill(R::new(x + (r.x - 1.0) * w, y + (r.y - 1.0) * h, (r.w + 2.0) * w, 3.0 * h), o));
        }
        self.runs(|r, n| g.fill(R::new(x + r.x * w, y + r.y * h, r.w * w, h), ink[n as usize - 1]));
    }
    /// Étire la partie visible sur toute la zone, avec retournement.
    fn stretch(&self, g: &mut Gfx, area: R, flip: (bool, bool), ink: [u32; 3]) {
        let c = self.content();
        if c.w < 1.0 {
            return;
        }
        let (w, h) = (area.w / c.w, area.h / c.h);
        self.runs(|r, n| {
            let (mut x, mut y) = ((r.x - c.x) * w, (r.y - c.y) * h);
            if flip.0 {
                x = area.w - x - r.w * w;
            }
            if flip.1 {
                y = area.h - y - h;
            }
            g.fill(R::new(area.x + x, area.y + y, r.w * w, h), ink[n as usize - 1]);
        });
    }
    fn runs(&self, mut f: impl FnMut(R, u8)) {
        for y in 0..16 {
            let mut x = 0;
            while x < self.px.len() {
                let (start, n) = (x, self.px[x][y]);
                while x < self.px.len() && self.px[x][y] == n {
                    x += 1;
                }
                if n != 0 {
                    f(R::new(start as f32, y as f32, (x - start) as f32, 1.0), n);
                }
            }
        }
    }
}

const HEART: [&str; 8] =
    [".##.##..", "#######.", "#######.", "#######.", "#######.", ".#####..", "..###...", "...#...."];
const SKULL: [&str; 12] = [
    "...######...", "..########..", ".##########.", ".##########.", ".#+++##+++#.", ".#+++##+++#.", ".#+++##+++#.",
    ".####++####.", "..########..", "...######...", "...#+##+#...", "...#+##+#...",
];

fn number(cfg: &Config, key: &str) -> u32 {
    cfg.get(key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

// --- Super Mario Bros. ---

struct Smb {
    key: String,
    world: u8,
    level: u8,
    mode: u8,
    end: bool,
    done: u32,
    loaded: bool,
}

impl Smb {
    fn new(id: u32) -> Self {
        Smb { key: format!("mario1.{id:08X}"), world: 255, level: 255, mode: 0, end: false, done: 0, loaded: false }
    }
    fn worlds(&self, g: &mut Gfx, first: u8) {
        for i in 0..4 {
            let (world, y) = (first + i, 24.0 + i as f32 * 230.0);
            g.center(&format!("{} {}", t("MONDE", "WORLD"), world + 1), WIDTH / 2.0, y, 16.0, RED);
            for level in 0..4 {
                let current = self.mode != 0 && (world, level) == (self.world, self.level);
                let row = R::new(24.0, y + 32.0 + level as f32 * 42.0, WIDTH - 48.0, 38.0);
                let done = self.done >> (world * 4 + level) & 1 != 0;
                check_row(g, row, &format!("{}-{}", world + 1, level + 1), 20.0, current, done);
            }
        }
    }
}

impl Panel for Smb {
    fn height(&self) -> f32 {
        940.0
    }
    fn update(&mut self, nes: &Nes, _: &[u32; 512], cfg: &mut Config) -> bool {
        if !self.loaded {
            (self.loaded, self.done) = (true, number(cfg, &self.key));
        }
        let ram = nes.ram();
        let (mode, world, level, engine) = (ram[0x770], ram[0x75F], ram[0x75C], ram[0x0E]);
        if mode > 3 || world > 7 || level > 3 {
            return false;
        }
        let old = self.done;
        if self.mode == 0 && mode == 1 && world == 0 && level == 0 {
            self.done = 0; // nouvelle partie
        }
        let same = (world, level) == (self.world, self.level);
        let end = mode == 1 && (engine == 4 || engine == 5);
        // Le numéro change un peu avant la fin de la marche : il faut la voir deux fois.
        if end && (engine == 4 || self.end && same) || mode == 2 && level == 3 {
            self.done |= 1 << (world * 4 + level);
        }
        (self.world, self.level, self.mode, self.end) = (world, level, mode, end);
        if self.done != old {
            cfg.set(&self.key, self.done);
        }
        true
    }
    fn left(&mut self, g: &mut Gfx) {
        self.worlds(g, 0);
    }
    fn right(&mut self, g: &mut Gfx) {
        self.worlds(g, 4);
    }
}

// --- Super Mario Bros. 3 ---

const MAP_TOP: usize = 24;
const MAP_BOTTOM: usize = 194;
/// Reconnaît la pose de Mario qui perd une vie parmi les dessins du jeu.
const DEATH_HASH: u64 = 0x4E80_2EA7_0446_D7AE;
const DEATH_TIME: f64 = 2.2;

struct Smb3 {
    key: String,
    loaded: bool,
    lives: [i32; 2],
    world: i32,
    steps: u32,
    /// Mondes finis (1 bit chacun), morts de Mario et de Luigi.
    done: [u32; 3],
    title: bool,
    polls: u32,
    recent: VecDeque<(Vec<u8>, usize)>,
    map: Option<Vec<u8>>,
    map_new: bool,
    map_tex: Option<Picture>,
    pose: Option<(Sprite, usize, usize)>,
    pose_ink: [[u32; 3]; 2],
    died: [Option<Instant>; 2],
}

impl Smb3 {
    fn new(id: u32) -> Self {
        Smb3 {
            key: format!("mario3.{id:08X}"),
            loaded: false,
            lives: [-1; 2],
            world: -1,
            steps: 0,
            done: [0; 3],
            title: false,
            polls: 0,
            recent: VecDeque::new(),
            map: None,
            map_new: false,
            map_tex: None,
            pose: None,
            pose_ink: [[0xFF00_0000; 3]; 2],
            died: [None; 2],
        }
    }
    fn limit(&self) -> usize {
        // Les sprites qui bougent changent un peu le compte.
        self.recent.iter().map(|m| m.1).max().unwrap_or(0).saturating_sub(400)
    }
    /// Garde l'image de la carte tant qu'elle est à l'écran, et la dernière complète ensuite.
    fn update_map(&mut self, nes: &Nes, pal: &[u32; 512]) {
        if nes.ram()[0x70A] != 0 {
            self.polls = 0;
            let limit = self.limit();
            if let Some(i) = self.recent.iter().rposition(|m| m.1 >= limit) {
                self.map = self.recent.swap_remove_back(i).map(|m| m.0);
                self.map_new = true;
            }
            self.recent.clear();
            return;
        }
        self.polls += 1;
        if self.polls < 8 {
            return; // le temps que la carte remplace l'écran précédent
        }
        let part = &nes.frame()[MAP_TOP * 256..MAP_BOTTOM * 256];
        let px: Vec<u8> = part
            .iter()
            .flat_map(|p| {
                let c = pal[*p as usize];
                [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]
            })
            .collect();
        let lit = px.chunks(4).filter(|c| c[..3] != [0; 3]).count();
        if lit < part.len() / 3 {
            return;
        }
        self.recent.push_back((px, lit));
        if self.recent.len() > 25 {
            self.recent.pop_front();
        }
        if lit >= self.limit() {
            self.map = self.recent.back().map(|m| m.0.clone());
            self.map_new = true;
        }
    }
    fn find_pose(chr: &[u8]) -> Option<(Sprite, usize, usize)> {
        for at in (0..chr.len().saturating_sub(Sprite::BYTES - 1)).step_by(Sprite::BYTES) {
            for flipped in [false, true] {
                let s = Sprite::new(chr, at, true, flipped);
                for clothes in 1..=3u8 {
                    for skin in (1..=3u8).filter(|s| *s != clothes) {
                        let h = (0..128).fold(0xCBF2_9CE4_8422_2325u64, |h, i| {
                            let c = s.px[i % 8][i / 8];
                            let v = if c == clothes { 1 } else if c == skin { 2 } else { 0 };
                            (h ^ v).wrapping_mul(0x100_0000_01B3)
                        });
                        if h == DEATH_HASH {
                            return Some((s, clothes as usize, skin as usize));
                        }
                    }
                }
            }
        }
        None
    }
    fn deaths(&self, g: &mut Gfx, who: usize, name: &str, ink: u32, y: f32) {
        let area = R::new(20.0, y, WIDTH - 40.0, 130.0);
        g.round(area, 6.0, 0xFFB5_EBF2);
        g.round(R { h: 38.0, ..area }, 6.0, ink);
        g.center(name, WIDTH / 2.0, y + 11.0, 16.0, WHITE);
        let icon = R::new(area.x + 12.0, y + 46.0, 90.0, 76.0);
        match &self.pose {
            Some((s, ..)) => {
                g.clip(Some(R::new(area.x, y + 38.0, area.w, area.h - 38.0)));
                // Comme dans le jeu : une courte pause, un saut, puis la chute.
                let time = self.died[who].map_or(-1.0, |d| d.elapsed().as_secs_f64() - 0.5);
                let dy = if (0.0..DEATH_TIME - 0.5).contains(&time) { (time * time * 280.0 - time * 170.0).min(100.0) } else { 0.0 };
                s.draw(g, icon.shift(0.0, dy as f32), self.pose_ink[who], None, false);
                g.clip(None);
            }
            None => g.pixels(&SKULL, icon.inflate(-8.0), |c| if c == b'#' { BLACK } else { 0xFFB5_EBF2 }),
        }
        let n = self.done[1 + who];
        g.center(&n.to_string(), area.x + 146.0, y + 70.0, if n > 99 { 24.0 } else { 30.0 }, BLACK);
    }
}

impl Panel for Smb3 {
    fn height(&self) -> f32 {
        940.0
    }
    fn animated(&self) -> bool {
        self.died.iter().flatten().any(|d| d.elapsed().as_secs_f64() < DEATH_TIME)
    }
    fn free(&mut self) {
        if let Some(t) = self.map_tex.take() {
            t.free();
        }
        self.map_new = self.map.is_some();
    }
    fn update(&mut self, nes: &Nes, pal: &[u32; 512], cfg: &mut Config) -> bool {
        if !self.loaded {
            self.loaded = true;
            let mut v = cfg.get(&self.key).unwrap_or_default().split(',').map(|n| n.parse().unwrap_or(0));
            self.done = std::array::from_fn(|_| v.next().unwrap_or(0));
            self.pose = Self::find_pose(nes.cart.board.chr_rom());
            if let Some((_, clothes, skin)) = &self.pose {
                for (who, c) in [0x16, 0x1A].into_iter().enumerate() {
                    self.pose_ink[who][clothes - 1] = pal[c] | 0xFF00_0000;
                    self.pose_ink[who][skin - 1] = pal[0x36] | 0xFF00_0000;
                }
            }
        }
        let ram = nes.ram();
        let Some(done) = nes.cart.board.wram_bytes().get(0x1D00..0x1D80) else { return false };
        let (world, lives) = (ram[0x727] as i32, [ram[0x736] as i32, ram[0x737] as i32]);
        if world > 8 || lives.iter().any(|l| *l > 99 && *l != 0xFF) {
            return false;
        }
        let steps: u32 = (0..0x40).map(|i| (done[i] | done[i + 0x40]).count_ones()).sum();
        if lives == [0, 0] && world == 0 && steps == 0 {
            // Les vies ne sont données qu'au début d'une partie.
            (self.title, self.polls) = (true, 0);
            return false;
        }
        let old = self.done;
        if std::mem::take(&mut self.title) {
            if world == 0 && steps == 0 {
                self.done = [0; 3];
            }
        } else {
            for i in 0..2 {
                let was = self.lives[i];
                if was >= 0 && (lives[i] == was - 1 || was == 0 && lives[i] == 0xFF) {
                    self.done[1 + i] += 1;
                    self.died[i] = Some(Instant::now());
                }
            }
            // Les sifflets passent par la zone de passage : monde suivant = boss battu.
            if (0..7).contains(&self.world) && world == self.world + 1 {
                self.done[0] |= 1 << self.world;
            }
        }
        (self.world, self.steps, self.lives) = (world, steps, lives);
        if self.done != old {
            cfg.set(&self.key, self.done.map(|n| n.to_string()).join(","));
        }
        self.update_map(nes, pal);
        true
    }
    fn left(&mut self, g: &mut Gfx) {
        let name = |n: i32| format!("{} {}", t("MONDE", "WORLD"), n);
        let title = if self.world == 8 { t("ZONE WARP", "WARP ZONE").to_string() } else { name(self.world + 1) };
        g.center(&title, WIDTH / 2.0, 28.0, 20.0, RED);
        if std::mem::take(&mut self.map_new) {
            if let Some(px) = &self.map {
                let new = g.texture(256, (MAP_BOTTOM - MAP_TOP) as u32, px, true);
                if let Some(old) = std::mem::replace(&mut self.map_tex, new.map(|tex| Picture { tex, small: None, w: 1.0, h: 1.0 })) {
                    old.free();
                }
            }
        }
        let map = R::new(8.0, 66.0, WIDTH - 16.0, (WIDTH - 16.0) * 0.75 * (MAP_BOTTOM - MAP_TOP) as f32 / 240.0);
        g.round(map.inflate(4.0), 4.0, OFF);
        g.fill(map, SLOT);
        if let Some(p) = &self.map_tex {
            g.image(&p.tex, map);
        }
        g.center(&format!("{}{}", t("Étapes finies : ", "Completed: "), self.steps), WIDTH / 2.0, map.bottom() + 22.0, 12.0, WHITE);
        let y = map.bottom() + 80.0;
        g.center(t("MONDES", "WORLDS"), WIDTH / 2.0, y, 16.0, RED);
        for i in 0..8 {
            let row = R::new(24.0, y + 36.0 + i as f32 * 62.0, WIDTH - 48.0, 50.0);
            check_row(g, row, &name(i + 1), 14.0, i == self.world, self.done[0] >> i & 1 != 0);
        }
    }
    fn right(&mut self, g: &mut Gfx) {
        g.center("BOSS", WIDTH / 2.0, 28.0, 20.0, RED);
        let frame = R::new(20.0, 70.0, WIDTH - 40.0, WIDTH - 40.0);
        g.round(frame.inflate(4.0), 8.0, RED);
        g.round(frame, 5.0, SLOT);
        if let Some(b) = BOSSES.get(self.world.max(0) as usize) {
            boss(g, b, frame.inflate(-20.0));
            g.center(b.name, WIDTH / 2.0, frame.bottom() + 24.0, 20.0, WHITE);
        } else {
            g.center("?", frame.cx(), frame.cy() - 32.0, 64.0, GRAY);
        }
        g.center(t("MORTS", "DEATHS"), WIDTH / 2.0, 420.0, 20.0, RED);
        self.deaths(g, 0, "MARIO", RED, 470.0);
        self.deaths(g, 1, "LUIGI", GREEN, 630.0);
    }
}

struct Boss {
    name: &'static str,
    hair: [&'static str; 6],
    /// Cheveux, deuxième couleur, peau.
    ink: [u32; 3],
    glasses: bool,
}
const NONE: &str = "................";
#[rustfmt::skip]
const BOSSES: [Boss; 8] = [
    Boss { name: "LARRY", glasses: false, ink: [0xFF3E_8BE8, 0xFF3E_8BE8, YELLOW],
        hair: [".......hh.......", "......hhhh......", ".....hhhhhh.....", ".....hhhhhh.....", "......hhhh......", "......hhhh......"] },
    Boss { name: "MORTON", glasses: false, ink: [WHITE, WHITE, 0xFF8A_6A4C],
        hair: [NONE, NONE, NONE, ".......hh.......", ".....hhhhhh.....", "....ssshhsss...."] },
    Boss { name: "WENDY", glasses: false, ink: [0xFFF0_6CA8, 0xFFB8_2C6C, YELLOW],
        hair: [NONE, "...hh......hh...", "...hhhh..hhhh...", "...hhhhHHhhhh...", "...hhhh..hhhh...", "...hhssssssh...."] },
    Boss { name: "IGGY", glasses: false, ink: [0xFF4C_C45A, 0xFF4C_C45A, YELLOW],
        hair: ["......h..h......", ".....hh..hh.....", ".....hhhhhh.....", "....hhhhhhhh....", ".....hhhhhh.....", "......hhhh......"] },
    Boss { name: "ROY", glasses: true, ink: [WHITE, WHITE, 0xFFE8_8AAE],
        hair: [NONE, NONE, NONE, NONE, ".....ssssss.....", "....ssssssss...."] },
    Boss { name: "LEMMY", glasses: false, ink: [0xFFF0_A030, 0xFF3E_8BE8, YELLOW],
        hair: [NONE, ".......hH.......", "......hhHH......", "....h.hhHH.H....", "....hhhhHHHH....", ".....hhhHHH....."] },
    Boss { name: "LUDWIG", glasses: false, ink: [0xFF2F_56C8, 0xFF2F_56C8, YELLOW],
        hair: ["....h..hh..h....", "..h.hhhhhhhh.h..", "..hhhhhhhhhhhh..", ".hhhhhhhhhhhhhh.", ".hhhhhhhhhhhhhh.", "..hhhhsssshhhh.."] },
    Boss { name: "BOWSER", glasses: false, ink: [0xFFE0_501C, 0xFFFB_E3B5, GREEN],
        hair: [".H.....hh.....H.", ".HH...hhhh...HH.", ".HHH.hhhhhh.HHH.", "..HHhhhhhhhhHH..", "...hhhhhhhhhh...", "...hhsssssshh..."] },
];
const FACE: [&str; 10] = [
    "...ssssssssss...", "..ssssssssssss..", "..sswwwsswwwss..", "..sswkwsswkwss..", "..sswkwsswkwss..",
    "..ssSSSSSSSSss..", ".sSSkSSSSSSkSSs.", ".sSSSSSSSSSSSSs.", "..SmmwmmmmwmmS..", "...SSSSSSSSSS...",
];
const GLASSES: [&str; 3] = ["..kkkkkkkkkkkk..", "..skkwksskkwks..", "..sskkkssskkks.."];

fn boss(g: &mut Gfx, b: &Boss, area: R) {
    let mut rows: Vec<&str> = b.hair.iter().chain(&FACE).copied().collect();
    if b.glasses {
        rows[8..11].copy_from_slice(&GLASSES);
    }
    g.pixels(&rows, area, |c| match c {
        b's' => b.ink[2],
        b'S' => 0xFFFB_E3B5,
        b'h' => b.ink[0],
        b'H' => b.ink[1],
        b'w' => WHITE,
        b'm' => 0xFF8C_1A1A,
        _ => BLACK,
    });
}

// --- The Legend of Zelda ---

/// Début de l'inventaire en mémoire ; les constantes qui suivent en donnent les cases.
const INVENTORY: usize = 0x656;
const SELECTED: usize = 0x00;
const SWORD: usize = 0x01;
const BOMBS: usize = 0x02;
const ARROWS: usize = 0x03;
const BOW: usize = 0x04;
const CANDLE: usize = 0x05;
const FLUTE: usize = 0x06;
const FOOD: usize = 0x07;
const POTION: usize = 0x08;
const ROD: usize = 0x09;
const RAFT: usize = 0x0A;
const BOOK: usize = 0x0B;
const RING: usize = 0x0C;
const LADDER: usize = 0x0D;
const MAGIC_KEY: usize = 0x0E;
const BRACELET: usize = 0x0F;
const LETTER: usize = 0x10;
const COMPASS: usize = 0x11;
const MAP: usize = 0x12;
const COMPASS9: usize = 0x13;
const MAP9: usize = 0x14;
const CLOCK: usize = 0x16;
const RUPEES: usize = 0x17;
const KEYS: usize = 0x18;
/// 4 bits hauts : cœurs possédés moins un ; 4 bits bas : cœurs pleins.
const HEARTS: usize = 0x19;
const PARTIAL: usize = 0x1A;
const TRIFORCE: usize = 0x1B;
const BOOMERANG: usize = 0x1E;
const MAGIC_BOOMERANG: usize = 0x1F;
const SHIELD: usize = 0x20;
const MAX_BOMBS: usize = 0x26;
const INVENTORY_LEN: usize = 0x27;

/// Couleurs d'un objet pas encore trouvé : une silhouette sombre.
const SILHOUETTE: [u32; 3] = [OFF, 0xFF26_262B, 0xFF3C_3C44];
/// À partir de ce numéro, la mémoire ne contient que la moitié gauche du dessin.
const FIRST_WIDE: usize = 0x62;
const TILES: usize = 0x78 * 16;

struct Zelda {
    inv: [u8; INVENTORY_LEN],
    level: u8,
    deaths: u8,
    tiles: Vec<u8>,
    pal: [u8; 16],
    ink: [[u32; 3]; 4],
    map: DungeonMap,
    map_ink: [u8; 2],
    room_pal: [u8; 4],
    room_stable: u32,
    room_light: f32,
    colors: Vec<u32>,
    flash: usize,
    start: Instant,
}

impl Default for Zelda {
    fn default() -> Self {
        Zelda {
            inv: [0; INVENTORY_LEN],
            level: 0,
            deaths: 0,
            tiles: vec![0; TILES],
            pal: [0x0F, 0x29, 0x27, 0x17, 0x0F, 0x02, 0x22, 0x30, 0x0F, 0x16, 0x27, 0x30, 0x0F, 0x0F, 0x1C, 0x16],
            ink: [[0; 3]; 4],
            map: DungeonMap::default(),
            map_ink: [0x27, 0x17],
            room_pal: [0; 4],
            room_stable: 0,
            room_light: 0.0,
            colors: vec![0; 64],
            flash: 0,
            start: Instant::now(),
        }
    }
}

fn light(rgb: u32) -> f32 {
    (rgb >> 16 & 255) as f32 * 0.3 + (rgb >> 8 & 255) as f32 * 0.59 + (rgb & 255) as f32 * 0.11
}
fn slot(g: &mut Gfx, r: R, on: bool) {
    g.round(r.inflate(4.0), 8.0, if on { RED } else { OFF });
    g.round(r, 5.0, SLOT);
}
/// Objets et équipement sont rangés sur 3 colonnes.
fn cell(i: usize, top: f32) -> R {
    R::new(18.0 + (i % 3) as f32 * 72.0, top + (i / 3) as f32 * 80.0, 60.0, 66.0)
}

impl Zelda {
    fn has(&self, i: usize) -> bool {
        self.inv[i] != 0
    }
    fn full_life(&self) -> bool {
        self.inv[HEARTS] & 15 == self.inv[HEARTS] >> 4 && self.inv[PARTIAL] >= 0x80
    }
    /// Évite d'afficher n'importe quoi si un hack range sa mémoire autrement.
    fn valid(d: &[u8]) -> bool {
        let hearts = d[HEARTS] >> 4;
        hearts >= 2
            && d[HEARTS] & 15 <= hearts
            && (8..=16).contains(&d[MAX_BOMBS])
            && d[BOMBS] <= d[MAX_BOMBS]
            && d[SELECTED] <= 15
            && d[SWORD] <= 3
            && d[BOW] <= 1
            && [ARROWS, CANDLE, POTION, RING, LETTER].iter().all(|i| d[*i] <= 2)
    }
    fn dungeon_items(inv: &[u8], level: u8) -> (bool, bool) {
        match level {
            0 => (false, false),
            1..=8 => (inv[MAP] >> (level - 1) & 1 != 0, inv[COMPASS] >> (level - 1) & 1 != 0),
            _ => (inv[MAP9] != 0, inv[COMPASS9] != 0),
        }
    }
    fn sprite(&self, tile: usize) -> Sprite {
        Sprite::new(&self.tiles, tile * 16, tile >= FIRST_WIDE, false)
    }
    fn link(&self) -> Sprite {
        Sprite::pair(&self.tiles, 0x58 * 16, 0x0A * 16)
    }
    fn link_ink(&self) -> [u32; 3] {
        // Link clignote tant que la montre arrête les ennemis.
        let n = if self.has(CLOCK) { self.start.elapsed().as_millis() / 66 % 4 } else { 0 };
        self.ink[n as usize]
    }
    fn item(&self, g: &mut Gfx, r: R, on: bool, tile: usize, palette: usize, centered: bool) {
        let ink = if on { self.ink[palette.min(2)] } else { SILHOUETTE };
        self.sprite(tile).draw(g, r, ink, None, centered);
    }
    fn item_n(&self, g: &mut Gfx, i: usize, r: R) {
        let v = |i: usize| self.inv[i] as usize;
        match i {
            0 => {
                let magic = self.has(MAGIC_BOOMERANG);
                self.item(g, r, self.has(BOOMERANG) || magic, 0x36, magic as usize, false)
            }
            1 => self.item(g, r, self.has(BOMBS), 0x34, 1, false),
            2 => {
                let d = r.w * 0.2;
                self.item(g, r.shift(-d, 0.0), self.has(ARROWS), 0x28, v(ARROWS).saturating_sub(1), false);
                self.item(g, r.shift(d, 0.0), self.has(BOW), 0x2A, 0, false);
            }
            3 => self.item(g, r, self.has(CANDLE), 0x26, v(CANDLE), false),
            4 => self.item(g, r, self.has(FLUTE), 0x24, 2, false),
            5 => self.item(g, r, self.has(FOOD), 0x22, 2, false),
            6 => self.item(g, r, self.has(POTION), 0x40, v(POTION), false),
            7 => self.item(g, r, self.has(ROD), 0x4A, 1, false),
            _ => self.item(g, r, self.has(LETTER), 0x4C, 1, false),
        }
    }
    /// Case de l'objet tenu en B, s'il est vraiment possédé.
    fn selected(&self) -> Option<usize> {
        let (i, owned) = match self.inv[SELECTED] {
            0 => (0, self.has(BOOMERANG) || self.has(MAGIC_BOOMERANG)),
            1 => (1, self.has(BOMBS)),
            2 => (2, self.has(ARROWS) && self.has(BOW)),
            4 => (3, self.has(CANDLE)),
            5 => (4, self.has(FLUTE)),
            6 => (5, self.has(FOOD)),
            7 => (6, self.has(POTION)),
            8 => (7, self.has(ROD)),
            15 => (8, self.has(LETTER)),
            _ => return None,
        };
        owned.then_some(i)
    }
    fn keys(&self) -> String {
        if self.has(MAGIC_KEY) { "A".into() } else { self.inv[KEYS].to_string() }
    }

    fn update_map_ink(&mut self, level: u8, playing: bool, p: [u8; 4]) {
        if level != self.level {
            (self.map_ink, self.room_light, self.room_stable) = ([0x27, 0x17], 0.0, 0);
        }
        if level == 0 || !playing {
            return;
        }
        // Les fondus et les salles sombres changent les couleurs : on garde les plus claires, stables.
        self.room_stable = if p == self.room_pal { self.room_stable + 1 } else { 0 };
        self.room_pal = p;
        let shade = |c: u8| light(self.colors[c as usize & 63]);
        let total: f32 = p[1..].iter().map(|c| shade(*c)).sum();
        if self.room_stable >= 5 && total > self.room_light {
            let mut c = [p[1], p[2], p[3]];
            c.sort_by(|a, b| shade(*a).total_cmp(&shade(*b)));
            (self.room_light, self.map_ink) = (total, [c[1], c[2]]);
        }
    }
}

impl Panel for Zelda {
    fn height(&self) -> f32 {
        800.0
    }
    fn animated(&self) -> bool {
        self.has(CLOCK)
    }
    fn update(&mut self, nes: &Nes, pal: &[u32; 512], _: &mut Config) -> bool {
        let ram = nes.ram();
        let (level, mode) = (ram[0x10], ram[0x12]);
        let inv: [u8; INVENTORY_LEN] = std::array::from_fn(|i| ram[INVENTORY + i]);
        if matches!(mode, 0 | 1 | 14 | 15) || level > 9 || !Self::valid(&inv) {
            return false;
        }
        let playing = mode == 5;
        self.colors = pal[..64].iter().map(|c| c | 0xFF00_0000).collect();
        if let Some(chr) = nes.cart.board.chr_ram_bytes().get(..TILES) {
            self.tiles.copy_from_slice(chr);
        }
        if playing {
            self.pal.copy_from_slice(&nes.ppu.palette[16..32]);
        }
        self.ink = std::array::from_fn(|i| std::array::from_fn(|j| self.colors[self.pal[i * 4 + 1 + j] as usize & 63]));
        self.update_map_ink(level, playing, std::array::from_fn(|i| nes.ppu.palette[8 + i]));
        self.map.update(nes, level, playing, Self::dungeon_items(&inv, level).0);
        let file = ram[0x16] as usize;
        self.deaths = if file < 3 { ram[0x630 + file] } else { 0 };
        (self.level, self.inv) = (level, inv);
        self.flash = (self.flash + 1) % 4;
        true
    }

    fn left(&mut self, g: &mut Gfx) {
        // Link, morts et cœurs
        self.link().draw(g, R::new(20.0, 4.0, 76.0, 64.0), self.link_ink(), None, false);
        g.center(t("MORTS", "DEATHS"), 164.0, 14.0, 16.0, RED);
        g.center(&self.deaths.to_string(), 164.0, 40.0, 24.0, WHITE);
        let (owned, full) = ((self.inv[HEARTS] >> 4) as usize + 1, (self.inv[HEARTS] & 15) as usize);
        let red = self.colors[0x16];
        for i in 0..owned {
            let a = R::new(14.0 + (i % 8) as f32 * 27.0, 82.0 + (i / 8) as f32 * 27.0, 24.0, 24.0);
            g.pixels(&HEART, a, |_| 0xFF46_464E);
            let part = if i < full { 255 } else if i == full { self.inv[PARTIAL] } else { 0 };
            if part > 0 {
                g.clip(Some(if part >= 0x80 { a } else { R { w: a.w / 2.0, ..a } }));
                g.pixels(&HEART, a, |_| red);
                g.clip(None);
            }
        }

        // Objets tenus
        let (b, a) = (R::new(36.0, 170.0, 72.0, 72.0), R::new(132.0, 170.0, 72.0, 72.0));
        g.center("B", 72.0, 146.0, 16.0, WHITE);
        g.center("A", 168.0, 146.0, 16.0, WHITE);
        slot(g, b, true);
        slot(g, a, true);
        let selected = self.selected();
        if let Some(i) = selected {
            self.item_n(g, i, b.inflate(-4.0));
        }
        if self.full_life() && self.has(SWORD) {
            // À vie pleine l'épée se lance : les quatre éclats du jeu dans les coins.
            let spark = self.sprite(0x30);
            let c = spark.content();
            let (w, h) = (c.w * Sprite::RATIO * 1.4, c.h * 1.4);
            let z = a.inflate(-4.0);
            for (fx, fy) in [(false, false), (true, false), (false, true), (true, true)] {
                let at = R::new(if fx { z.right() - w } else { z.x }, if fy { z.bottom() - h } else { z.y }, w, h);
                spark.stretch(g, at, (fx, fy), self.ink[self.flash]);
            }
        }
        let sword = self.inv[SWORD] as usize;
        self.item(g, a.inflate(-4.0), sword > 0, if sword == 3 { 0x48 } else { 0x20 }, sword.saturating_sub(1), true);

        g.center(t("OBJETS", "ITEMS"), WIDTH / 2.0, 264.0, 16.0, RED);
        for i in 0..9 {
            let r = cell(i, 294.0);
            slot(g, r, selected == Some(i));
            self.item_n(g, i, r.inflate(-4.0));
        }
        if self.has(BOMBS) {
            let r = cell(1, 294.0);
            g.right(&self.inv[BOMBS].to_string(), r.right() - 4.0, r.bottom() - 15.0, 12.0, WHITE);
        }

        // Donjon
        let title = if self.level == 0 { "HYRULE".to_string() } else { format!("{} {}", t("DONJON", "DUNGEON"), self.level) };
        g.center(&title, WIDTH / 2.0, 550.0, 16.0, RED);
        let area = R::new(12.0, 584.0, 216.0, 176.0);
        g.round(area.inflate(4.0), 4.0, OFF);
        let (has_map, has_compass) = Self::dungeon_items(&self.inv, self.level);
        let ink = if self.level == 0 { [self.colors[0]; 2] } else { self.map_ink.map(|c| self.colors[c as usize & 63]) };
        let marks = self.map.draw(g, area, has_map, has_compass, ink);
        if let Some(r) = marks.triforce {
            self.sprite(0x6E).draw(g, r, self.ink[2], Some(0xFFFF_FFFF), true);
        }
        if let Some(r) = marks.link {
            self.link().draw(g, r, self.link_ink(), Some(0xFF00_0000), false);
        }
    }

    fn right(&mut self, g: &mut Gfx) {
        let counts = [(0x32, 2, self.inv[RUPEES].to_string()), (0x2E, 2, self.keys()), (0x34, 1, self.inv[BOMBS].to_string())];
        for (i, (tile, pal, n)) in counts.iter().enumerate() {
            let r = R::new(12.0 + i as f32 * 74.0, 8.0, 68.0, 112.0);
            slot(g, r, false);
            self.item(g, R { h: 76.0, ..r }.inflate(-4.0), true, *tile, *pal, false);
            g.center(n, r.cx(), r.bottom() - 30.0, 18.0, WHITE);
        }

        g.center(t("ÉQUIPEMENT", "EQUIPMENT"), WIDTH / 2.0, 146.0, 16.0, RED);
        let gear = [
            (RAFT, 0x6C, 0),
            (BOOK, 0x42, 2),
            (RING, 0x46, self.inv[RING] as usize),
            (LADDER, 0x76, 0),
            (MAGIC_KEY, 0x2C, 2),
            (BRACELET, 0x4E, 2),
            (SHIELD, 0x56, 0),
            (CLOCK, 0x66, 2),
        ];
        for (i, (item, tile, pal)) in gear.into_iter().enumerate() {
            let r = cell(i, 178.0).shift(if i >= 6 { 36.0 } else { 0.0 }, 0.0);
            slot(g, r, item == CLOCK && self.has(CLOCK));
            self.item(g, r.inflate(-4.0), self.has(item), tile, pal, false);
        }

        g.center("TRIFORCE", WIDTH / 2.0, 432.0, 16.0, RED);
        for i in 0..8 {
            let (x, y) = (39.0 + (i % 4) as f32 * 54.0, 464.0 + (i / 4) as f32 * 84.0);
            let found = self.inv[TRIFORCE] >> i & 1 != 0;
            g.triangle(x, y, 23.0, 42.0, if found { YELLOW } else { OFF });
            g.center(&(i + 1).to_string(), x, y + 52.0, 12.0, if found { WHITE } else { GRAY });
        }

        let (has_map, has_compass) = Self::dungeon_items(&self.inv, self.level);
        let (map, compass) = (R::new(36.0, 630.0, 72.0, 72.0), R::new(132.0, 630.0, 72.0, 72.0));
        let key = R::new(36.0, 718.0, 168.0, 72.0);
        for r in [map, compass, key] {
            slot(g, r, false);
        }
        self.item(g, map.inflate(-4.0), has_map, 0x4C, 2, false);
        self.item(g, compass.inflate(-4.0), has_compass, 0x6A, 2, false);
        self.item(g, R { w: 72.0, ..key }.inflate(-4.0), true, 0x2E, 2, false);
        g.center(&format!("x{}", self.keys()), key.x + 112.0, key.cy() - 12.0, 24.0, WHITE);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn panneau_selon_le_jeu() {
        let h = |n: &str| super::find(n, 0).map(|p| p.height());
        assert_eq!(h("Zelda no Densetsu FR"), Some(800.0));
        assert_eq!(h("Zelda II - The Adventure of Link (USA)"), None);
        assert_eq!(h("Super Mario Bros. (World)"), Some(940.0));
        assert_eq!(h("Super Mario Bros. 3 (USA)"), Some(940.0));
        assert_eq!(h("Super Mario Bros. 2 (USA)"), None);
        assert_eq!(h("Super Mario Bros. + Duck Hunt (USA)"), None);
        assert_eq!(h("Contra (USA)"), None);
    }
}
