//! Carte du donjon en cours dans The Legend of Zelda : les salles apparaissent quand
//! elles sont visitées, comme dans le menu du jeu.
//!
//! Les salles sont numérotées de 0 à 127 (16 colonnes, 8 lignes) et plusieurs donjons
//! se partagent la même grille. La disposition vient de la mémoire du jeu ; comme elle
//! n'est pas au même endroit selon les versions, elle est retrouvée par recoupement.

use crate::gfx::{Gfx, R};
use nes_core::Nes;

const ROOMS: usize = 128;
/// Zone montrée : une bordure vide reste autour des salles, comme dans le jeu.
const COLS: f32 = 9.0;
const ROWS: f32 = 10.0;

const FLAGS: usize = 0x6FF; // une page pour les niveaux 1 à 6, la suivante pour 7 à 9
const VISITED: u8 = 0x20;

// Fiche du donjon en mémoire, relative à son début
const ENTRANCE: usize = 2;
const TRIFORCE: usize = 3;
const FLAGS_AT: usize = 4;
const NUMBER: usize = 6;
const MASK: usize = 0x12;
const INFO: usize = MASK + 16;
/// Portes haut/bas, avant la fiche dans la version cartouche ; gauche/droite suivent.
const DOORS: isize = -0x32D;

const UP: u8 = 8;
const DOWN: u8 = 4;
const LEFT: u8 = 2;
const RIGHT: u8 = 1;
const DIRS: [(u8, i32, i32); 4] = [(UP, 0, -1), (DOWN, 0, 1), (LEFT, -1, 0), (RIGHT, 1, 0)];

fn opposite(d: u8) -> u8 {
    match d {
        UP => DOWN,
        DOWN => UP,
        LEFT => RIGHT,
        _ => LEFT,
    }
}
fn neighbor(room: usize, x: i32, y: i32) -> Option<usize> {
    let (c, r) = ((room % 16) as i32 + x, (room / 16) as i32 + y);
    ((0..16).contains(&c) && (0..8).contains(&r)).then_some((r * 16 + c) as usize)
}
/// Type de porte : 0 ouverte, 1 mur, le reste s'ouvre ou se découvre.
fn door(doors: &[u8], room: usize, d: u8) -> u8 {
    let v = doors[room + if d == UP || d == DOWN { 0 } else { ROOMS }];
    v >> if d == UP || d == LEFT { 5 } else { 2 } & 7
}

pub struct DungeonMap {
    level: u8,
    rooms: [bool; ROOMS],
    flags: [u8; ROOMS],
    /// Portes franchies par le joueur.
    passed: [u8; ROOMS],
    doors: Option<Vec<u8>>,
    all: bool,
    screen_read: bool,
    triforce: Option<usize>,
    link: usize,
    previous: Option<usize>,
    stable: u32,
    wait: u32,
}

impl Default for DungeonMap {
    fn default() -> Self {
        DungeonMap {
            level: 0,
            rooms: [false; ROOMS],
            flags: [0; ROOMS],
            passed: [0; ROOMS],
            doors: None,
            all: false,
            screen_read: false,
            triforce: None,
            link: 0,
            previous: None,
            stable: 0,
            wait: 0,
        }
    }
}

#[derive(Default)]
pub struct Marks {
    pub link: Option<R>,
    pub triforce: Option<R>,
}

impl DungeonMap {
    pub fn update(&mut self, nes: &Nes, level: u8, playing: bool, has_map: bool) {
        let ram = nes.ram();
        if level != self.level {
            *self = DungeonMap { level, ..Default::default() };
        }
        let page = FLAGS + if level >= 7 { ROOMS } else { 0 };
        // La dernière salle de la page haute dépasse d'un octet la mémoire interne.
        self.flags = std::array::from_fn(|i| ram.get(page + i).copied().unwrap_or(0));
        let room = (ram[0xEB] & 0x7F) as usize;
        self.stable = if self.previous == Some(room) { self.stable + 1 } else { 0 };
        if level > 0 {
            if let Some(from) = self.previous {
                for (d, x, y) in DIRS {
                    if neighbor(from, x, y) == Some(room) {
                        self.passed[from] |= d;
                        self.passed[room] |= opposite(d);
                    }
                }
            }
            if !self.screen_read && self.doors.is_none() {
                self.search(nes.cart.board.wram_bytes(), page);
            }
            if playing && self.stable >= 3 && !self.screen_read {
                self.read_screen(nes, room, has_map);
            }
            if !self.all && self.flags[room] & VISITED != 0 {
                self.rooms = self.connected(room);
            }
        }
        self.previous = Some(room);
        if level == 0 || self.rooms[room] {
            self.link = room; // inchangé dans les passages souterrains, absents de la carte
        }
    }

    /// Sans la fiche du donjon : seulement les salles visitées qui se touchent.
    fn connected(&self, start: usize) -> [bool; ROOMS] {
        let mut rooms = [false; ROOMS];
        let mut todo = vec![start];
        while let Some(r) = todo.pop() {
            if !std::mem::replace(&mut rooms[r], true) {
                todo.extend(DIRS.iter().filter_map(|(_, x, y)| neighbor(r, *x, *y)).filter(|n| self.flags[*n] & VISITED != 0));
            }
        }
        rooms
    }

    fn search(&mut self, mem: &[u8], page: usize) {
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        self.wait = 10;
        for at in 0..mem.len().saturating_sub(INFO - 1) {
            let m = &mem[at..];
            if m[NUMBER] == self.level
                && m[FLAGS_AT..FLAGS_AT + 2] == (page as u16).to_le_bytes()
                && m[ENTRANCE] < 128
                && m[TRIFORCE] < 128
                && self.flags[m[ENTRANCE] as usize] & VISITED != 0
                && self.load(mem, at)
            {
                return;
            }
        }
    }

    /// L'ordre des bits et le décalage des colonnes varient : les portes disent lequel est juste.
    fn load(&mut self, mem: &[u8], at: usize) -> bool {
        let (entrance, triforce) = (mem[at + ENTRANCE] as usize, mem[at + TRIFORCE] as usize);
        let mut layouts = Vec::new();
        for shift in 0..16 {
            for reversed in [false, true] {
                let rooms: [bool; ROOMS] = std::array::from_fn(|i| {
                    let (row, col) = (i / 16, (i + shift) & 15);
                    mem[at + MASK + col] >> if reversed { row } else { 7 - row } & 1 != 0
                });
                if rooms[entrance] && rooms[triforce] {
                    layouts.push(rooms);
                }
            }
        }
        let last = mem.len().saturating_sub(2 * ROOMS);
        let usual = usize::try_from(at as isize + DOORS).ok();
        let mut best = 4; // trois erreurs acceptées au plus
        for o in usual.into_iter().chain(0..=last).filter(|o| *o <= last) {
            for rooms in &layouts {
                let doors = &mem[o..o + 2 * ROOMS];
                let e = door_errors(doors, rooms, entrance, best);
                if e < best {
                    best = e;
                    (self.rooms, self.all, self.triforce) = (*rooms, true, Some(triforce));
                    self.doors = Some(doors.to_vec());
                }
            }
            if best == 0 {
                break;
            }
        }
        best < 4
    }

    /// La petite carte affichée par le jeu a toujours raison : elle complète ou corrige.
    fn read_screen(&mut self, nes: &Nes, room: usize, has_map: bool) {
        // Le point de Link utilise la palette 0, celui de la Triforce une autre.
        let dots: Vec<(i32, i32, u8)> = nes
            .ppu
            .oam
            .chunks(4)
            .filter(|s| s[1] == 0x3E && s[0] < 64)
            .map(|s| (s[3] as i32, s[0] as i32, s[2] & 3))
            .collect();
        let link: Vec<_> = dots.iter().filter(|d| d.2 == 0).collect();
        let [me] = link[..] else { return };
        for d in dots.iter().filter(|d| d.2 != 0) {
            let step = |a: i32, unit: f32| (a as f32 / unit).round() as i32;
            self.triforce = neighbor(room, step(d.0 - me.0, 8.0), step(d.1 - me.1, 4.0)).or(self.triforce);
        }
        if !has_map {
            return;
        }
        let shift = me.0 / 8 - (room % 16) as i32;
        let (vram, tiles) = (nes.cart.board.vram_bytes(), nes.cart.board.chr_ram_bytes());
        let mut rooms = [false; ROOMS];
        for (i, on) in rooms.iter_mut().enumerate() {
            let col = (i % 16) as i32 + shift;
            if (2..10).contains(&col) {
                let tile = vram[(3 + i / 32) * 32 + col as usize] as usize;
                let half = 0x1000 + tile * 16 + i / 16 % 2 * 4;
                *on = tiles.get(half..half + 12).is_some_and(|t| t[..4].iter().chain(&t[8..]).any(|b| *b != 0));
            }
        }
        if rooms[room] && rooms.iter().filter(|r| **r).count() > 4 {
            self.screen_read = true;
            if rooms != self.rooms {
                self.doors = None;
            }
            (self.rooms, self.all) = (rooms, true);
        }
    }

    fn door_visible(&self, room: usize, d: u8) -> bool {
        // Jamais plus que ce que montre le jeu : les autres portes attendent d'être ouvertes.
        (self.flags[room] | self.passed[room]) & d != 0 || self.doors.as_ref().is_some_and(|doors| door(doors, room, d) == 0)
    }

    /// Dessine la carte ; rend les places de Link et de la Triforce.
    pub fn draw(&self, g: &mut Gfx, area: R, has_map: bool, has_compass: bool, ink: [u32; 2]) -> Marks {
        const BLACK: u32 = 0xFF00_0000;
        let clamp = |r: R| R {
            x: r.x.clamp(area.x, (area.right() - r.w).max(area.x)),
            y: r.y.clamp(area.y, (area.bottom() - r.h).max(area.y)),
            ..r
        };
        g.fill(area, ink[0]);
        if self.level == 0 {
            let (w, h) = (area.w / 16.0, area.h / 8.0);
            let at = R::new(area.x + (self.link % 16) as f32 * w, area.y + (self.link / 16) as f32 * h, w, h);
            return Marks { link: Some(clamp(at.inflate(w / 7.0))), triforce: None };
        }
        let cols = || (0..ROOMS).filter(|i| self.rooms[*i]).map(|i| i % 16);
        let first = cols().min().map_or(0.0, |a| (a as f32 + cols().max().unwrap_or(a) as f32 + 1.0 - COLS) / 2.0);
        let (w, h) = (area.w / COLS, area.h / ROWS);
        let cell = |i: usize| R::new(area.x + ((i % 16) as f32 - first) * w, area.y + (i / 16 + 1) as f32 * h, w, h);
        let inside = |c: R| R::new(c.x + w / 8.0, c.y + h / 8.0, w * 0.75, h * 0.75);
        for i in (0..ROOMS).filter(|i| self.rooms[*i]) {
            let visited = self.flags[i] & VISITED != 0;
            if !visited && !has_map {
                continue;
            }
            let (c, r) = (cell(i), inside(cell(i)));
            g.fill(r, if visited { BLACK } else { ink[1] });
            for (d, ..) in DIRS.iter().filter(|d| visited && self.door_visible(i, d.0)) {
                let (dw, dh) = (w / 4.0, h / 4.0);
                g.fill(
                    match *d {
                        UP => R::new(c.cx() - dw / 2.0, c.y, dw, r.y - c.y),
                        DOWN => R::new(c.cx() - dw / 2.0, r.bottom(), dw, c.bottom() - r.bottom()),
                        LEFT => R::new(c.x, c.cy() - dh / 2.0, r.x - c.x, dh),
                        _ => R::new(r.right(), c.cy() - dh / 2.0, c.right() - r.right(), dh),
                    },
                    BLACK,
                );
            }
        }
        let mut mark = |room: Option<usize>, size: f32| {
            room.map(|i| {
                g.fill(inside(cell(i)), BLACK);
                clamp(cell(i).center(w * size, h * size))
            })
        };
        let triforce = mark(self.triforce.filter(|_| has_compass), 0.95);
        let link = mark(self.rooms[self.link].then_some(self.link), 0.72);
        Marks { link, triforce }
    }
}

/// Une porte doit exister des deux côtés, et seule celle de l'entrée mène dehors.
fn door_errors(doors: &[u8], rooms: &[bool; ROOMS], entrance: usize, limit: usize) -> usize {
    let (mut errors, mut open, mut walls) = (0, 0, 0);
    for i in (0..ROOMS).filter(|i| rooms[*i]) {
        for (d, x, y) in DIRS {
            let is_door = door(doors, i, d) != 1;
            if is_door { open += 1 } else { walls += 1 }
            let want = match neighbor(i, x, y).filter(|n| rooms[*n]) {
                Some(n) => door(doors, n, opposite(d)) != 1,
                None => i == entrance && d == DOWN,
            };
            if is_door != want {
                errors += 1;
                if errors >= limit {
                    return errors;
                }
            }
        }
    }
    if open >= 10 && walls >= 10 { errors } else { limit }
}
