//! MMC3 et ses nombreux dérivés, ainsi que la famille Namco 108.

use crate::board::{Board, Mirror};
use crate::cart::Mapper;
use crate::persist;
use crate::state::State;

/// Détecte les montées de la ligne A12 du bus graphique, en ignorant les plus brèves.
#[derive(Default)]
pub struct A12 {
    low_since: u64,
    high: bool,
}
impl A12 {
    #[inline]
    pub fn rise(&mut self, addr: u16, b: &Board, min_low: u64) -> bool {
        let high = addr & 0x1000 != 0;
        if high == self.high {
            return false;
        }
        let now = b.bus_cycle();
        let edge = high && now - self.low_since.min(now) >= min_low;
        if !high {
            self.low_since = now;
        }
        self.high = high;
        edge
    }
    pub fn persist(&mut self, s: &mut State) {
        persist!(s; self.low_since, self.high);
    }
}

pub struct Mmc3 {
    id: u16,
    sel: u8,
    r: [u8; 8],
    wram: u8,
    latch: u8,
    count: u8,
    reload: bool,
    irq_on: bool,
    a12: A12,
    /// Registres propres aux dérivés.
    x: [u8; 8],
}

impl Mmc3 {
    pub fn new(id: u16) -> Self {
        Mmc3 {
            id,
            sel: 0,
            r: [0, 2, 4, 5, 6, 7, 0, 1],
            wram: 0x80,
            latch: 0,
            count: 0,
            reload: false,
            irq_on: false,
            a12: A12::default(),
            x: [0; 8],
        }
    }
    fn simple108(&self) -> bool {
        matches!(self.id, 76 | 88 | 95 | 154 | 206)
    }

    fn prg_bank(&self, b: &mut Board, slot: u16, n: i32) {
        let x = self.x.map(|v| v as i32);
        let n = match self.id {
            // Multi-jeux : la banque est limitée puis décalée vers le jeu choisi.
            37 => match x[0] & 7 {
                0..=2 => n & 7,
                3 => n & 7 | 8,
                7 => n & 7 | 0x18,
                _ => n & 15 | 0x10,
            },
            44 => {
                let g = x[0].min(6);
                n & if g == 6 { 0x1F } else { 0x0F } | g << 4
            }
            45 => n & (0x3F ^ x[3] & 0x3F) | x[1],
            47 => n & 15 | (x[0] & 1) << 4,
            49 => n & 15 | (x[0] & 0xC0) >> 2,
            52 if x[0] & 8 != 0 => n & 15 | (x[0] & 7) << 4,
            52 => n & 0x1F | (x[0] & 6) << 4,
            205 => {
                let g = x[0] & 3;
                n & if g < 2 { 0x1F } else { 0x0F } | g << 4
            }
            _ => n,
        };
        b.prg(slot, 8, n);
    }
    fn chr_bank(&self, b: &mut Board, slot: u16, n: i32) {
        let x = self.x.map(|v| v as i32);
        let a = slot * 0x400;
        let n = match self.id {
            12 => n | if slot < 4 { (x[0] & 1) << 8 } else { (x[0] & 0x10) << 4 },
            37 => n & 0x7F | (x[0] & 4) << 5,
            44 => {
                let g = x[0].min(6);
                n & if g == 6 { 0xFF } else { 0x7F } | g << 7
            }
            45 if b.has_chr_rom() => n & (0xFF >> (15 - (x[2] & 15)).min(8)) | x[0] | (x[2] & 0xF0) << 4,
            47 => n & 0x7F | (x[0] & 1) << 7,
            49 => n & 0x7F | (x[0] & 0xC0) << 1,
            52 if x[0] & 0x40 != 0 => n & 0x7F | (x[0] & 4 | x[0] >> 4 & 3) << 7,
            52 => n & 0xFF | (x[0] & 4 | x[0] >> 4 & 2) << 7,
            115 => n | x[1] << 8,
            205 => {
                let g = x[0] & 3;
                n & if g < 2 { 0xFF } else { 0x7F } | g << 7
            }
            // Cartes mêlant ROM et RAM graphiques.
            74 | 119 | 191 | 192 | 194 | 195 => {
                let ram = match self.id {
                    74 => n & !1 == 8,
                    119 => n & 0x40 != 0,
                    191 => n & 0x80 != 0,
                    192 => n & !3 == 8,
                    194 => n < 2,
                    _ => n < 4,
                };
                let n = if ram && self.id == 119 { n & 0x3F } else { n };
                return b.chr_src(a, 1, n, ram);
            }
            _ => n,
        };
        b.chr(a, 1, n);
    }

    fn update(&mut self, b: &mut Board) {
        let r = self.r.map(|v| v as i32);
        if self.simple108() {
            return self.update108(b);
        }
        let (p6, p7) = (r[6] & 0x3F, r[7] & 0x3F);
        if self.id == 245 {
            // Waixing : le bit 1 du premier registre choisit le bloc de 512 Ko.
            let hi = (r[0] & 2) << 5;
            let last = if b.prg_len() >= 0x80000 { 0x3F | hi } else { -1 };
            let (p6, p7) = (p6 | hi, p7 | hi);
            let l = if self.sel & 0x40 == 0 { [p6, p7, last - 1, last] } else { [last - 1, p7, p6, last] };
            l.into_iter().enumerate().for_each(|(i, n)| b.prg(0x8000 + i as u16 * 0x2000, 8, n));
        } else {
            // Les gros jeux amateurs utilisent plus de 6 bits de banque.
            let big = b.prg_len() > 0x80000 && self.id == 4;
            let (p6, p7) = if big { (r[6], r[7]) } else { (p6, p7) };
            let flip = self.sel & 0x40 != 0;
            self.prg_bank(b, if flip { 0xC000 } else { 0x8000 }, p6);
            self.prg_bank(b, 0xA000, p7);
            self.prg_bank(b, if flip { 0x8000 } else { 0xC000 }, if big { -2 } else { 0x3E });
            self.prg_bank(b, 0xE000, if big { -1 } else { 0x3F });
            if self.last_bank_is_plain() {
                b.prg(if flip { 0x8000 } else { 0xC000 }, 8, -2);
                b.prg(0xE000, 8, -1);
            }
        }
        let inv = if self.sel & 0x80 != 0 { 4 } else { 0 };
        if self.id == 245 && !b.has_chr_rom() {
            b.chr(0, 4, (inv != 0) as i32);
            b.chr(0x1000, 4, (inv == 0) as i32);
        } else {
            for (slot, n) in [r[0] & !1, r[0] | 1, r[1] & !1, r[1] | 1, r[2], r[3], r[4], r[5]].into_iter().enumerate() {
                self.chr_bank(b, slot as u16 ^ inv, n);
            }
        }
        match self.id {
            115 if self.x[0] & 0x80 != 0 => {
                let n = self.x[0] as i32 & 15;
                if self.x[0] & 0x20 != 0 {
                    b.prg(0x8000, 32, n >> 1);
                } else {
                    b.prg(0x8000, 16, n);
                    b.prg(0xC000, 16, n);
                }
            }
            49 if self.x[0] & 1 == 0 => b.prg(0x8000, 32, self.x[0] as i32 >> 4 & 3),
            // TxSROM : la table de noms suit le bit 7 des banques graphiques.
            118 => {
                let src = if inv == 0 { [r[0], r[0], r[1], r[1]] } else { [r[2], r[3], r[4], r[5]] };
                (0..4).for_each(|i| b.nt_vram(i, (src[i] >> 7) as u32));
            }
            _ => {}
        }
        self.wram_update(b);
    }
    fn last_bank_is_plain(&self) -> bool {
        !matches!(self.id, 37 | 44 | 45 | 47 | 49 | 52 | 205)
    }
    fn wram_update(&self, b: &mut Board) {
        if b.submapper == 1 && self.id == 4 {
            return; // MMC6 : protection fine, sans effet sur les deux jeux concernés
        }
        // On ignore la protection : plusieurs jeux au mauvais en-tête en dépendent.
        b.wram(0);
    }

    fn update108(&mut self, b: &mut Board) {
        let r = self.r.map(|v| v as i32 & 0x3F);
        b.prg(0x8000, 8, r[6] & 15);
        b.prg(0xA000, 8, r[7] & 15);
        b.prg(0xC000, 16, -1);
        if self.id == 76 {
            (0..4).for_each(|i| b.chr(i * 0x800, 2, r[i as usize + 2]));
            return;
        }
        let hi = if matches!(self.id, 88 | 154) { 0x40 } else { 0 };
        b.chr(0, 2, r[0] >> 1);
        b.chr(0x800, 2, r[1] >> 1);
        (0..4).for_each(|i| b.chr(0x1000 + i * 0x400, 1, r[i as usize + 2] | hi));
        if self.id == 95 {
            (0..4).for_each(|i| b.nt_vram(i, (self.r[i / 2] >> 5 & 1) as u32));
        }
    }

    fn clock_irq(&mut self, b: &mut Board) {
        let before = self.count;
        if self.count == 0 || self.reload {
            self.count = self.latch;
        } else {
            self.count -= 1;
        }
        // Révision ancienne : pas d'IRQ répétée quand la valeur est zéro.
        let old = b.submapper == 4 || self.id == 12;
        if self.count == 0 && self.irq_on && (!old || before > 0 || self.reload) {
            b.irq = true;
        }
        self.reload = false;
    }
}

impl Mapper for Mmc3 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.ppu_bus = !self.simple108();
        b.hooks.cpu_read = matches!(self.id, 12 | 115);
        if self.id == 45 {
            self.x[2] = 0x0F;
        }
        if matches!(self.id, 88 | 154) {
            self.r = [0; 8];
        }
        if b.header_mirror == Mirror::FourScreen {
            b.set_mirror(Mirror::FourScreen);
        }
        self.update(b);
    }
    fn reset(&mut self, b: &mut Board) {
        self.x = [0; 8];
        if self.id == 45 {
            self.x[2] = 0x0F;
        }
        self.update(b);
    }

    fn read(&mut self, _b: &mut Board, addr: u16) -> Option<u8> {
        match self.id {
            12 if addr < 0x6000 => Some(1),
            115 if (0x5000..0x6000).contains(&addr) => Some(self.x[2]),
            _ => None,
        }
    }

    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            let wram = addr >= 0x6000;
            match self.id {
                12 if (0x4132..0x6000).contains(&addr) => self.x[0] = v,
                37 | 47 if wram => self.x[0] = v,
                45 if wram && self.x[3] & 0x40 == 0 => {
                    let i = self.x[4] as usize & 3;
                    self.x[i] = v;
                    self.x[4] = (i as u8 + 1) & 3;
                }
                49 if wram => self.x[0] = v,
                52 if wram && self.x[0] & 0x80 == 0 => self.x[0] = v,
                115 if addr >= 0x4100 => match addr {
                    0x5080 => self.x[2] = v,
                    _ if addr & 1 != 0 => self.x[1] = v & 1,
                    _ => self.x[0] = v,
                },
                205 if wram => self.x[0] = v,
                _ => return,
            }
            return self.update(b);
        }
        if self.simple108() {
            if self.id == 154 {
                b.mirror_ab(v & 0x40 != 0);
            }
            if addr < 0xA000 {
                if addr & 1 == 0 { self.sel = v & 7 } else { self.r[(self.sel & 7) as usize] = v }
                self.update(b);
            }
            return;
        }
        match addr & 0xE001 {
            0x8000 => {
                self.sel = v;
                self.update(b);
            }
            0x8001 => {
                self.r[(self.sel & 7) as usize] = v;
                self.update(b);
            }
            0xA000 => {
                if b.header_mirror != Mirror::FourScreen && self.id != 118 {
                    b.mirror_vh(v & 1 != 0);
                }
            }
            0xA001 => {
                self.wram = v;
                if self.id == 44 {
                    self.x[0] = v & 7;
                    self.update(b);
                }
            }
            0xC000 => self.latch = v,
            0xC001 => {
                self.count = 0;
                self.reload = true;
            }
            0xE000 => {
                self.irq_on = false;
                b.irq = false;
            }
            _ => self.irq_on = true,
        }
    }

    #[inline]
    fn ppu_bus(&mut self, b: &mut Board, addr: u16) {
        if self.a12.rise(addr, b, 3) {
            self.clock_irq(b);
        }
    }
    fn quiet_lines(&self) -> u32 {
        if !self.irq_on {
            return u32::MAX;
        }
        let left = if self.reload || self.count == 0 { self.latch } else { self.count - 1 };
        // Au pire quatre fronts par ligne, avec des sprites 8×16 pris dans les deux tables.
        left as u32 / 4
    }

    fn state(&mut self, s: &mut State) {
        persist!(s; self.sel, self.r, self.wram, self.latch, self.count, self.reload, self.irq_on, self.x);
        self.a12.persist(s);
    }
}
