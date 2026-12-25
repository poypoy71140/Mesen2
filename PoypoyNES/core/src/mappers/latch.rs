//! Cartouches simples : une écriture choisit directement les banques.

use crate::board::{Board, Mirror};
use crate::cart::Mapper;
use crate::persist;
use crate::state::State;

pub struct Latch {
    id: u16,
    r: [u8; 8],
}
impl Latch {
    pub fn new(id: u16) -> Self {
        Latch { id, r: [0; 8] }
    }
    /// Puce de protection JV001 / 22211 : (écriture, sortie).
    fn txc_write(&mut self, jv: bool, addr: u16, v: u8) {
        // r : 0 accumulateur, 1 inverseur, 2 attente, 3 sortie, 4 incrément, 5 inversion
        let mask = if jv { 0x0F } else { 0x07 };
        if addr >= 0x8000 {
            self.r[3] = self.r[0] & 0x0F | if jv { self.r[1] & 0xF0 } else { (self.r[1] & 8) << 1 };
            return;
        }
        match addr & 0xE103 {
            0x4100 if self.r[4] != 0 => self.r[0] = self.r[0].wrapping_add(1),
            0x4100 => self.r[0] = (self.r[0] & !mask | self.r[2] & mask) ^ if self.r[5] != 0 { 0xFF } else { 0 },
            0x4101 => self.r[5] = v & 1,
            0x4102 => {
                self.r[2] = v & mask;
                self.r[1] = v & !mask;
            }
            0x4103 => self.r[4] = v & 1,
            _ => {}
        }
    }
    fn txc_read(&self, jv: bool) -> u8 {
        let mask = if jv { 0x0F } else { 0x07 };
        self.r[0] & mask | (self.r[1] ^ if self.r[5] != 0 { 0xFF } else { 0 }) & !mask
    }
    fn txc_banks(&self, b: &mut Board) {
        let o = self.r[3] as i32;
        if self.id == 132 {
            b.prg(0x8000, 32, o >> 2 & 1);
            b.chr(0, 8, o & 3);
        } else {
            b.prg(0x8000, 32, (o & 0x20) >> 4 | o & 1);
            b.chr(0, 8, (o & 0x1E) >> 1);
        }
    }
}

/// Paire de banques de 16 Ko, ou une seule répétée.
fn prg_pair(b: &mut Board, single: bool, bank: i32) {
    if single {
        b.prg(0x8000, 16, bank);
        b.prg(0xC000, 16, bank);
    } else {
        b.prg(0x8000, 32, bank >> 1);
    }
}

const LUT_PRG: [[u8; 4]; 4] = [[0, 1, 2, 3], [3, 2, 1, 0], [0, 2, 1, 3], [3, 1, 2, 0]];
const LUT_CHR: [[u8; 8]; 8] = [
    [0, 1, 2, 3, 4, 5, 6, 7],
    [0, 2, 1, 3, 4, 6, 5, 7],
    [0, 1, 4, 5, 2, 3, 6, 7],
    [0, 4, 1, 5, 2, 6, 3, 7],
    [0, 4, 2, 6, 1, 5, 3, 7],
    [0, 2, 4, 6, 1, 3, 5, 7],
    [7, 6, 5, 4, 3, 2, 1, 0],
    [7, 6, 5, 4, 3, 2, 1, 0],
];

impl Mapper for Latch {
    fn init(&mut self, b: &mut Board) {
        let last16 = |b: &mut Board| {
            b.prg(0x8000, 16, 0);
            b.prg(0xC000, 16, -1);
        };
        match self.id {
            2 | 30 | 70 | 71 | 72 | 78 | 89 | 92 | 93 | 94 | 152 | 232 => last16(b),
            13 => {
                b.chr(0, 4, 0);
                b.chr(0x1000, 4, 0);
            }
            7 => b.mirror_ab(false),
            // La banque fixe est la première, l'autre est commutée.
            97 => {
                b.prg(0x8000, 16, -1);
                b.prg(0xC000, 16, 0);
            }
            180 => {
                b.prg(0x8000, 16, 0);
                b.prg(0xC000, 16, 0);
            }
            77 => {
                b.set_mirror(Mirror::FourScreen);
                b.chr(0, 2, 0);
                b.chr_ram(0x800, 2, 0);
                b.chr_ram(0x1000, 4, 1);
            }
            164 => b.prg(0x8000, 32, 15),
            132 | 147 => {
                self.r[5] = (self.id == 147) as u8;
                b.hooks.cpu_read = true;
            }
            150 | 243 | 212 | 225 | 234 => b.hooks.cpu_read = true,
            _ => {}
        }
        match self.id {
            15 | 41 | 46 | 57 | 58 | 62 | 178 | 200 | 202..=204 | 212 | 213 | 225 | 227..=229 | 231 | 242 | 255 => {
                if self.id == 41 {
                    self.write(b, 0x6000, 0);
                }
                self.write(b, if self.id == 178 { 0x4800 } else { 0x8000 }, 0);
            }
            60 => self.reset(b),
            230 => {
                self.r[0] = 1;
                self.reset(b);
            }
            _ => {}
        }
    }

    fn reset(&mut self, b: &mut Board) {
        match self.id {
            60 => {
                let n = self.r[0] as i32;
                prg_pair(b, true, n);
                b.chr(0, 8, n);
                self.r[0] = (self.r[0] + 1) & 3;
            }
            230 => {
                self.r[0] ^= 1;
                b.prg(0x8000, 16, if self.r[0] == 0 { 0 } else { 8 });
                b.prg(0xC000, 16, if self.r[0] == 0 { 7 } else { 9 });
                b.mirror_vh(self.r[0] != 0);
            }
            234 => {
                self.r = [0; 8];
                b.prg(0x8000, 32, 0);
                b.chr(0, 8, 0);
            }
            15 | 46 | 226 | 228 | 231 | 242 => {
                if self.id == 46 {
                    self.write(b, 0x6000, 0);
                }
                self.write(b, 0x8000, 0);
            }
            _ => {}
        }
    }

    fn read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        match self.id {
            132 | 147 if addr < 0x6000 => {
                let mut v = b.open_bus;
                if addr & 0x103 == 0x100 {
                    let r = self.txc_read(self.id == 147);
                    v = if self.id == 147 { (r & 0x3F) << 2 | r >> 6 } else { v & 0xF0 | r & 0x0F };
                }
                self.txc_banks(b);
                Some(v)
            }
            150 | 243 if addr & 0xC101 == 0x4101 && addr < 0x8000 => {
                Some(b.open_bus & 0xF8 | self.r[self.latched()] & 7)
            }
            212 if addr & 0xE010 == 0x6000 => Some(b.read_prg(addr) | 0x80),
            225 if (0x5800..0x6000).contains(&addr) => Some(self.r[(addr & 3) as usize] & 0x0F),
            234 if addr >= 0xFF80 => {
                // Maxi 15 : le simple fait de lire ces adresses choisit la banque.
                let v = b.read_prg(addr);
                if addr <= 0xFF9F && self.r[0] & 0x3F == 0 {
                    self.r[0] = v;
                    b.mirror_vh(v & 0x80 != 0);
                    self.maxi15(b);
                } else if (0xFFE8..=0xFFF7).contains(&addr) {
                    self.r[1] = v & 0x71;
                    self.maxi15(b);
                }
                Some(v)
            }
            _ => None,
        }
    }

    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        let (a, d) = (addr as i32, v as i32);
        // Registres hors de $8000-$FFFF
        if addr < 0x8000 {
            match self.id {
                34 if addr >= 0x7FFD && b.has_chr_rom() => match addr {
                    0x7FFD => b.prg(0x8000, 32, d & 1),
                    0x7FFE => b.chr(0, 4, d & 15),
                    _ => b.chr(0x1000, 4, d & 15),
                },
                38 if addr >= 0x7000 => {
                    b.prg(0x8000, 32, d & 3);
                    b.chr(0, 8, d >> 2 & 3);
                }
                41 if addr >= 0x6000 && addr < 0x6800 => {
                    self.r[0] = (a & 7) as u8;
                    self.r[1] = self.r[1] & 3 | (a >> 1 & 0x0C) as u8;
                    b.prg(0x8000, 32, a & 7);
                    b.chr(0, 8, self.r[1] as i32);
                    b.mirror_vh(a & 0x20 != 0);
                }
                46 if addr >= 0x6000 => {
                    self.r[0] = v;
                    self.rumble(b);
                }
                79 | 113 | 146 if addr & 0xE100 == 0x4100 => {
                    if self.id == 113 {
                        b.prg(0x8000, 32, d >> 3 & 7);
                        b.chr(0, 8, d & 7 | d >> 3 & 8);
                        b.mirror_vh(d & 0x80 == 0);
                    } else {
                        b.prg(0x8000, 32, d >> 3 & 1);
                        b.chr(0, 8, d & 7);
                    }
                }
                86 if addr & 0xF000 == 0x6000 => {
                    b.prg(0x8000, 32, d >> 4 & 3);
                    b.chr(0, 8, d & 3 | d >> 4 & 4);
                }
                87 if addr >= 0x6000 => b.chr(0, 8, (d & 1) << 1 | d >> 1 & 1),
                101 if addr >= 0x6000 => b.chr(0, 8, d),
                132 => {
                    self.txc_write(false, addr, v & 15);
                    self.txc_banks(b);
                }
                147 => self.txc_write(true, addr, v >> 2 | v << 6),
                133 if addr & 0x6100 == 0x4100 => {
                    b.prg(0x8000, 32, d >> 2 & 1);
                    b.chr(0, 8, d & 3);
                }
                140 if addr >= 0x6000 => {
                    b.prg(0x8000, 32, d >> 4 & 3);
                    b.chr(0, 8, d & 15);
                }
                145 if addr & 0xE100 == 0x4100 => b.chr(0, 8, d >> 7),
                148 | 149 => {}
                150 | 243 => match addr & 0xC101 {
                    0x4100 => self.set_latched(v & 7),
                    0x4101 => {
                        let i = self.latched();
                        self.r[i] = self.r[i] & 0x70 | v & 7;
                        self.sachen374(b);
                    }
                    _ => {}
                },
                164 if (0x5000..0x6000).contains(&addr) => {
                    match addr & 0x7300 {
                        0x5000 => self.r[0] = v & 15,
                        0x5100 => self.r[1] = v & 15,
                        _ => return,
                    }
                    b.prg(0x8000, 32, (self.r[1] as i32) << 4 | self.r[0] as i32);
                }
                178 if (0x4800..0x5000).contains(&addr) => {
                    self.r[(addr & 3) as usize] = v;
                    let (s, big) = (self.r[1] as i32 & 7, (self.r[2] as i32) << 3);
                    let m = self.r[0];
                    if m & 2 != 0 {
                        b.prg(0x8000, 16, big | s);
                        b.prg(0xC000, 16, big | if m & 4 != 0 { 6 | s & 1 } else { 7 });
                    } else {
                        prg_pair(b, m & 4 != 0, big | s);
                    }
                    b.wram(self.r[3] as i32 & 3);
                    b.mirror_vh(m & 1 != 0);
                }
                184 if addr >= 0x6000 => {
                    b.chr(0, 4, d & 7);
                    b.chr(0x1000, 4, 0x80 | d >> 4 & 7);
                }
                225 if addr >= 0x5800 && addr < 0x6000 => self.r[(addr & 3) as usize] = v & 15,
                240 if addr < 0x6000 => {
                    b.prg(0x8000, 32, d >> 4);
                    b.chr(0, 8, d & 15);
                }
                246 if (0x6000..0x6800).contains(&addr) => {
                    if addr & 4 == 0 {
                        b.prg(0x8000 + (addr & 3) * 0x2000, 8, d);
                    } else {
                        b.chr((addr & 3) * 0x800, 2, d);
                    }
                }
                _ => {}
            }
            return;
        }
        match self.id {
            2 => b.prg(0x8000, 16, d),
            3 => b.chr(0, 8, d),
            7 => {
                b.prg(0x8000, 32, d & 15);
                b.mirror_ab(d & 0x10 != 0);
            }
            11 | 144 => {
                // Mapper 144 : une résistance laisse passer le bit 0 de la ROM.
                let d = if self.id == 144 { d & (b.read_prg(addr) as i32 | 0xFE) } else { d };
                b.prg(0x8000, 32, d & 15);
                b.chr(0, 8, d >> 4);
            }
            13 => b.chr(0x1000, 4, d & 3),
            15 => {
                let sub = d >> 7;
                let bank = (d & 0x7F) << 1;
                b.mirror_vh(d & 0x40 != 0);
                let p = |b: &mut Board, l: [i32; 4]| {
                    for (i, n) in l.into_iter().enumerate() {
                        b.prg(0x8000 + i as u16 * 0x2000, 8, n);
                    }
                };
                b.chr(0, 8, 0);
                let lo = bank | sub;
                match a & 3 {
                    0 => p(b, [bank ^ sub, (bank + 1) ^ sub, (bank + 2) ^ sub, (bank + 3) ^ sub]),
                    2 => p(b, [lo; 4]),
                    m => {
                        let hi = if m == 3 { lo } else { bank | 0x0E | sub };
                        p(b, [lo, lo + 1, hi, hi + 1]);
                    }
                }
                if a & 3 == 0 || a & 3 == 3 {
                    b.chr_protect();
                }
            }
            30 => {
                b.prg(0x8000, 16, d & 0x1F);
                b.chr(0, 8, d >> 5 & 3);
                if matches!(b.header_mirror, Mirror::ScreenA | Mirror::ScreenB) {
                    b.mirror_ab(d & 0x80 != 0);
                }
            }
            34 if !b.has_chr_rom() => b.prg(0x8000, 32, d),
            39 | 241 => b.prg(0x8000, 32, d),
            41 if self.r[0] >= 4 => {
                self.r[1] = self.r[1] & 0x0C | v & 3;
                b.chr(0, 8, self.r[1] as i32);
            }
            46 => {
                self.r[1] = v;
                self.rumble(b);
            }
            57 => {
                self.r[(addr >> 11 & 1) as usize] = v;
                let (x, y) = (self.r[0] as i32, self.r[1] as i32);
                b.mirror_vh(y & 8 != 0);
                b.chr(0, 8, (x & 0x40) >> 3 | (x | y) & 7);
                prg_pair(b, y & 0x10 == 0, y >> 5 & 7);
            }
            58 => {
                prg_pair(b, a & 0x40 != 0, a & 7);
                b.chr(0, 8, a >> 3 & 7);
                b.mirror_vh(a & 0x80 != 0);
            }
            61 => {
                prg_pair(b, a & 0x10 != 0, (a & 15) << 1 | a >> 5 & 1);
                b.mirror_vh(a & 0x80 != 0);
            }
            62 => {
                prg_pair(b, a & 0x20 != 0, a >> 8 & 0x3F | a & 0x40);
                b.chr(0, 8, (a & 0x1F) << 2 | d & 3);
                b.mirror_vh(a & 0x80 != 0);
            }
            66 => {
                b.prg(0x8000, 32, d >> 4 & 3);
                b.chr(0, 8, d & 3);
            }
            70 | 152 => {
                b.prg(0x8000, 16, d >> 4 & 7);
                b.chr(0, 8, d & 15);
                if self.id == 152 {
                    b.mirror_ab(d & 0x80 != 0);
                }
            }
            71 => {
                if addr >= 0xC000 || b.submapper != 1 && addr < 0x9000 {
                    b.prg(0x8000, 16, d);
                } else if addr < 0xA000 && (b.submapper == 1 || addr & 0xF000 == 0x9000) {
                    // Fire Hawk est le seul jeu à changer d'écran ainsi.
                    b.mirror_ab(d & 0x10 != 0);
                } else {
                    b.prg(0x8000, 16, d);
                }
            }
            72 | 92 => {
                // La banque change quand le bit de commande passe de 0 à 1.
                let rise = v & !self.r[0];
                self.r[0] = v;
                if rise & 0x80 != 0 {
                    b.prg(if self.id == 72 { 0x8000 } else { 0xC000 }, 16, d & 15);
                }
                if rise & 0x40 != 0 {
                    b.chr(0, 8, d & 15);
                }
            }
            77 => {
                b.prg(0x8000, 32, d & 15);
                b.chr(0, 2, d >> 4);
            }
            78 => {
                b.prg(0x8000, 16, d & 7);
                b.chr(0, 8, d >> 4);
                if b.submapper == 3 {
                    b.mirror_vh(d & 8 == 0);
                } else {
                    b.mirror_ab(d & 8 != 0);
                }
            }
            89 => {
                b.prg(0x8000, 16, d >> 4 & 7);
                b.chr(0, 8, d & 7 | d >> 4 & 8);
                b.mirror_ab(d & 8 != 0);
            }
            93 => {
                b.prg(0x8000, 16, d >> 4 & 7);
                if d & 1 != 0 {
                    b.chr(0, 8, 0);
                } else {
                    b.chr_unmap();
                }
            }
            94 => b.prg(0x8000, 16, d >> 2 & 7),
            97 if addr < 0xC000 => {
                b.prg(0xC000, 16, d & 0x1F);
                match d >> 6 {
                    0 => b.set_mirror(Mirror::ScreenA),
                    1 => b.mirror_vh(true),
                    2 => b.mirror_vh(false),
                    _ => b.set_mirror(Mirror::ScreenB),
                }
            }
            107 => {
                b.prg(0x8000, 32, d >> 1);
                b.chr(0, 8, d);
            }
            132 => {
                self.txc_write(false, addr, v & 15);
                self.txc_banks(b);
            }
            147 => {
                self.txc_write(true, addr, v >> 2 | v << 6);
                self.txc_banks(b);
            }
            148 => {
                b.prg(0x8000, 32, d >> 3 & 1);
                b.chr(0, 8, d & 7);
            }
            149 => b.chr(0, 8, d >> 7),
            177 => {
                b.prg(0x8000, 32, d & 0x1F);
                b.mirror_vh(d & 0x20 != 0);
            }
            180 => b.prg(0xC000, 16, d & 7),
            185 => {
                // Protection : les graphismes ne sont visibles qu'avec la bonne valeur.
                let on = match b.submapper {
                    4..=7 => d & 3 == b.submapper as i32 - 4,
                    _ => d & 0x0F != 0 && d != 0x13,
                };
                if on { b.chr(0, 8, 0) } else { b.chr_unmap() }
            }
            200 => {
                prg_pair(b, true, a & 7);
                b.chr(0, 8, a & 7);
                b.mirror_vh(a & 8 == 0);
            }
            201 => {
                b.prg(0x8000, 32, a & 7);
                b.chr(0, 8, a & 7);
            }
            202 => {
                let n = a >> 1 & 7;
                b.prg(0x8000, 16, n);
                b.prg(0xC000, 16, if a & 9 == 9 { n + 1 } else { n });
                b.chr(0, 8, n);
                b.mirror_vh(a & 1 != 0);
            }
            203 => {
                prg_pair(b, true, d >> 2);
                b.chr(0, 8, d & 3);
            }
            204 => {
                let m = a & 6;
                let low = if m == 6 { 0 } else { a & 1 };
                b.prg(0x8000, 16, m + low);
                b.prg(0xC000, 16, m + if m == 6 { 1 } else { a & 1 });
                b.chr(0, 8, m + low);
                b.mirror_vh(a & 0x10 != 0);
            }
            212 => {
                prg_pair(b, a & 0x4000 == 0, a & 7);
                b.chr(0, 8, a & 7);
                b.mirror_vh(a & 8 != 0);
            }
            213 => {
                b.chr(0, 8, a >> 3 & 7);
                b.prg(0x8000, 32, a >> 1 & 3);
            }
            225 | 255 => {
                let hi = a >> 8 & 0x40;
                prg_pair(b, a & 0x1000 != 0, a >> 6 & 0x3F | hi);
                b.chr(0, 8, a & 0x3F | hi);
                b.mirror_vh(a & 0x2000 != 0);
            }
            226 => {
                self.r[(addr & 1) as usize] = v;
                let x = self.r[0] as i32;
                prg_pair(b, x & 0x20 != 0, x & 0x1F | (x & 0x80) >> 2 | (self.r[1] as i32 & 1) << 6);
                b.mirror_vh(x & 0x40 == 0);
            }
            227 => {
                let n = a >> 2 & 0x1F | (a & 0x100) >> 3;
                let (s, l) = (a & 1 != 0, a & 0x200 != 0);
                if a & 0x80 != 0 {
                    prg_pair(b, !s, n);
                } else {
                    b.prg(0x8000, 16, if s { n & 0x3E } else { n });
                    b.prg(0xC000, 16, if l { n | 7 } else { n & 0x38 });
                }
                b.mirror_vh(a & 2 != 0);
            }
            228 => {
                let chip = (a >> 11 & 3).min(2);
                prg_pair(b, a & 0x20 != 0, a >> 6 & 0x1F | chip << 5);
                b.chr(0, 8, (a & 15) << 2 | d & 3);
                b.mirror_vh(a & 0x2000 != 0);
            }
            229 => {
                b.chr(0, 8, a & 0xFF);
                if a & 0x1E == 0 { b.prg(0x8000, 32, 0) } else { prg_pair(b, true, a & 0x1F) }
                b.mirror_vh(a & 0x20 != 0);
            }
            230 => {
                if self.r[0] == 0 {
                    b.prg(0x8000, 16, d & 7);
                } else {
                    let n = d & 0x1F;
                    b.prg(0x8000, 16, 8 + if d & 0x20 != 0 { n } else { n & 0x1E });
                    b.prg(0xC000, 16, 8 + if d & 0x20 != 0 { n } else { n | 1 });
                    b.mirror_vh(d & 0x40 == 0);
                }
            }
            231 => {
                let n = a >> 5 & 1 | a & 0x1E;
                b.prg(0x8000, 16, n & 0x1E);
                b.prg(0xC000, 16, n);
                b.mirror_vh(a & 0x80 != 0);
            }
            232 => {
                if addr < 0xC000 { self.r[0] = v >> 3 & 3 } else { self.r[1] = v & 3 }
                let outer = (self.r[0] as i32) << 2;
                b.prg(0x8000, 16, outer | self.r[1] as i32);
                b.prg(0xC000, 16, outer | 3);
            }
            242 => {
                b.mirror_vh(a & 2 != 0);
                b.prg(0x8000, 32, a >> 3 & 15);
            }
            244 => {
                if d & 8 != 0 {
                    b.chr(0, 8, LUT_CHR[(d >> 4 & 7) as usize][(d & 7) as usize] as i32);
                } else {
                    b.prg(0x8000, 32, LUT_PRG[(d >> 4 & 3) as usize][(d & 3) as usize] as i32);
                }
            }
            _ => {}
        }
    }

    fn state(&mut self, s: &mut State) {
        persist!(s; self.r);
        // Les index de registres restent dans le tableau.
        if matches!(self.id, 150 | 243) {
            self.r[0] &= 0x77;
        }
    }
}

impl Latch {
    fn rumble(&self, b: &mut Board) {
        let (x, y) = (self.r[0] as i32, self.r[1] as i32);
        b.prg(0x8000, 32, (x & 15) << 1 | y & 1);
        b.chr(0, 8, (x & 0xF0) >> 1 | y >> 4 & 7);
    }
    fn maxi15(&self, b: &mut Board) {
        let (o, i) = (self.r[0] as i32, self.r[1] as i32);
        if o & 0x40 != 0 {
            b.prg(0x8000, 32, o & 0x0E | i & 1);
            b.chr(0, 8, (o & 0x0E) << 2 | i >> 4 & 7);
        } else {
            b.prg(0x8000, 32, o & 0x0F);
            b.chr(0, 8, (o & 0x0F) << 2 | i >> 4 & 3);
        }
    }
    /// 74LS374N : le numéro du registre choisi vit dans les bits hauts de r[0].
    fn latched(&self) -> usize {
        (self.r[0] >> 4 & 7) as usize
    }
    fn set_latched(&mut self, n: u8) {
        self.r[0] = self.r[0] & 7 | n << 4;
    }
    fn sachen374(&mut self, b: &mut Board) {
        let r = self.r.map(|x| x as i32 & 7);
        b.chr(0, 8, if self.id == 150 { (r[4] & 1) << 2 | r[6] & 3 } else { r[2] & 1 | (r[4] & 1) << 1 | (r[6] & 3) << 2 });
        b.prg(0x8000, 32, r[5] & 3);
        match r[7] >> 1 & 3 {
            0 => (0..4).for_each(|i| b.nt_vram(i, (i == 3) as u32)),
            1 => b.mirror_vh(true),
            2 => b.mirror_vh(false),
            _ => b.set_mirror(Mirror::ScreenA),
        }
    }
}
