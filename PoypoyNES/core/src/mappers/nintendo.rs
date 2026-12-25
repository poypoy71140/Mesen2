//! MMC1, MMC2, MMC4 et MMC5.

use crate::apu::Pulse;
use crate::board::Board;
use crate::cart::Mapper;
use crate::persist;
use crate::state::State;

// --- MMC1 (Zelda, Metroid…) ---

#[derive(Default)]
pub struct Mmc1 {
    /// MMC1A : la RAM ne peut pas être coupée.
    always_ram: bool,
    shift: u8,
    count: u8,
    last_write: u64,
    ctrl: u8,
    chr: [u8; 2],
    prg: u8,
}
impl Mmc1 {
    pub fn new(always_ram: bool) -> Self {
        Mmc1 { always_ram, ..Default::default() }
    }
    fn update(&self, b: &mut Board) {
        b.set_mirror(match self.ctrl & 3 {
            0 => crate::board::Mirror::ScreenA,
            1 => crate::board::Mirror::ScreenB,
            2 => crate::board::Mirror::Vertical,
            _ => crate::board::Mirror::Horizontal,
        });
        let (c0, c1) = (self.chr[0] as i32, self.chr[1] as i32);
        if self.ctrl & 0x10 != 0 {
            b.chr(0, 4, c0);
            b.chr(0x1000, 4, c1);
        } else {
            b.chr(0, 8, c0 >> 1);
        }
        // SUROM / SXROM : un bit graphique choisit la moitié de 512 Ko.
        let big = b.prg_len() > 0x40000;
        let outer = if big { c0 & 0x10 } else { 0 };
        let n = self.prg as i32 & 15;
        let last = if big { outer | 15 } else { -1 };
        if b.submapper == 5 {
            b.prg(0x8000, 32, 0);
        } else {
            match self.ctrl >> 2 & 3 {
                2 => {
                    b.prg(0x8000, 16, outer);
                    b.prg(0xC000, 16, outer | n);
                }
                3 => {
                    b.prg(0x8000, 16, outer | n);
                    b.prg(0xC000, 16, last);
                }
                _ => b.prg(0x8000, 32, (outer | n) >> 1),
            }
        }
        let bank = match b.wram_len() {
            0..=0x2000 => 0,
            // Le banc à pile est le second sur les cartes de 16 Ko.
            0x4000 => c0 >> 3 & 1 ^ 1,
            _ => c0 >> 2 & 3,
        };
        b.wram_access(bank, self.always_ram || self.prg & 0x10 == 0, true);
    }
}
impl Mapper for Mmc1 {
    fn init(&mut self, b: &mut Board) {
        self.ctrl = 0x0C;
        self.update(b);
    }
    fn reset(&mut self, b: &mut Board) {
        self.shift = 0;
        self.count = 0;
        self.ctrl |= 0x0C;
        self.update(b);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            return;
        }
        // Deux écritures collées (instructions INC, ASL…) : la seconde est ignorée.
        let glued = b.cpu_cycle.wrapping_sub(self.last_write) < 2;
        self.last_write = b.cpu_cycle;
        if v & 0x80 != 0 {
            self.shift = 0;
            self.count = 0;
            self.ctrl |= 0x0C;
            self.update(b);
        } else if !glued {
            self.shift |= (v & 1) << self.count;
            self.count += 1;
            if self.count == 5 {
                match addr >> 13 & 3 {
                    0 => self.ctrl = self.shift,
                    1 => self.chr[0] = self.shift,
                    2 => self.chr[1] = self.shift,
                    _ => self.prg = self.shift,
                }
                self.shift = 0;
                self.count = 0;
                self.update(b);
            }
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.shift, self.count, self.last_write, self.ctrl, self.chr, self.prg);
        self.count = self.count.min(4);
    }
}

// --- MMC2 (Punch-Out!!) et MMC4 (Fire Emblem) ---

pub struct Mmc2 {
    mmc4: bool,
    chr: [u8; 4],
    latch: [bool; 2],
    last: u16,
}
impl Mmc2 {
    pub fn new(mmc4: bool) -> Self {
        Mmc2 { mmc4, chr: [0; 4], latch: [true; 2], last: 0 }
    }
    fn update(&self, b: &mut Board) {
        b.chr(0, 4, self.chr[self.latch[0] as usize] as i32);
        b.chr(0x1000, 4, self.chr[2 + self.latch[1] as usize] as i32);
    }
}
impl Mapper for Mmc2 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.ppu_bus = true;
        if self.mmc4 {
            b.prg(0xC000, 16, -1);
        } else {
            b.prg(0x8000, 32, -1);
        }
        self.update(b);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr >> 12 {
            0xA if self.mmc4 => b.prg(0x8000, 16, v as i32 & 15),
            0xA => b.prg(0x8000, 8, v as i32 & 15),
            n @ 0xB..=0xE => {
                self.chr[n as usize - 0xB] = v & 0x1F;
                self.update(b);
            }
            0xF => b.mirror_vh(v & 1 != 0),
            _ => {}
        }
    }
    fn quiet_lines(&self) -> u32 {
        u32::MAX
    }
    /// Lire la tuile $FD ou $FE bascule la banque, à partir de la lecture suivante.
    fn ppu_bus(&mut self, b: &mut Board, addr: u16) {
        let prev = std::mem::replace(&mut self.last, addr);
        if prev >= 0x2000 || prev & 0xFF8 == addr & 0xFF8 && prev >> 12 == addr >> 12 {
            return;
        }
        let side = (prev >> 12 & 1) as usize;
        let hit = match prev & 0xFFF {
            0xFD8..=0xFDF => false,
            0xFE8..=0xFEF => true,
            _ => return,
        };
        if side == 0 && !self.mmc4 && prev & 7 != 0 {
            return; // la MMC2 ne réagit qu'à la première ligne sur ce côté
        }
        if self.latch[side] != hit {
            self.latch[side] = hit;
            self.update(b);
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.chr, self.latch, self.last);
    }
}

// --- MMC5 (Castlevania III…) ---

pub struct Mmc5 {
    ex: Box<[u8; 0x400]>,
    prg_mode: u8,
    chr_mode: u8,
    protect: [u8; 2],
    ex_mode: u8,
    nt_map: u8,
    fill: [u8; 2],
    prg: [u8; 5],
    chr: [u16; 12],
    chr_hi: u8,
    last_chr_high: bool,
    using_a: bool,
    tall_sprites: bool,
    split: [u8; 3],
    mul: [u8; 2],
    irq_target: u8,
    irq_on: bool,
    irq_pending: bool,
    line: u8,
    in_frame: bool,
    need_frame: bool,
    idle: u8,
    last_addr: u16,
    same: u8,
    tile: u8,
    ex_tile: u16,
    ex_left: u8,
    ex_bank: i32,
    in_split: bool,
    split_tile: u16,
    // Son
    pulse: [Pulse; 2],
    pcm: u8,
    pcm_read: bool,
    env_timer: u16,
    odd: bool,
}
impl Default for Mmc5 {
    fn default() -> Self {
        Mmc5 {
            ex: Box::new([0; 0x400]),
            prg_mode: 3,
            chr_mode: 0,
            protect: [0; 2],
            ex_mode: 0,
            nt_map: 0,
            fill: [0; 2],
            prg: [0, 0, 0, 0, 0xFF],
            chr: [0; 12],
            chr_hi: 0,
            last_chr_high: false,
            using_a: true,
            tall_sprites: false,
            split: [0; 3],
            mul: [0; 2],
            irq_target: 0,
            irq_on: false,
            irq_pending: false,
            line: 0,
            in_frame: false,
            need_frame: false,
            idle: 0,
            last_addr: 0,
            same: 0,
            tile: 0,
            ex_tile: 0,
            ex_left: 0,
            ex_bank: 0,
            in_split: false,
            split_tile: 0,
            pulse: [Pulse::without_sweep(), Pulse::without_sweep()],
            pcm: 0,
            pcm_read: false,
            env_timer: 0,
            odd: false,
        }
    }
}
impl Mmc5 {
    fn update_prg(&self, b: &mut Board) {
        let writable = self.protect == [2, 1];
        let ram_bank = |b: &Board, n: u8| {
            let n = n as i32 & 7;
            // Deux puces de 8 Ko : le bit 2 choisit la puce.
            if b.wram_len() == 0x4000 { n >> 2 } else { n }
        };
        let set = |b: &mut Board, addr: u16, kb: usize, v: u8, rom: bool| {
            let n8 = kb as i32 / 8;
            if rom || v & 0x80 != 0 {
                b.prg(addr, kb, (v as i32 & 0x7F) / n8);
            } else {
                let n = ram_bank(b, v);
                b.prg_ram(addr, kb, n / n8, writable);
            }
        };
        let n = ram_bank(b, self.prg[0]);
        b.prg_ram(0x6000, 8, n, writable);
        let p = self.prg;
        match self.prg_mode {
            0 => set(b, 0x8000, 32, p[4], true),
            1 => {
                set(b, 0x8000, 16, p[2], false);
                set(b, 0xC000, 16, p[4], true);
            }
            2 => {
                set(b, 0x8000, 16, p[2], false);
                set(b, 0xC000, 8, p[3], false);
                set(b, 0xE000, 8, p[4], true);
            }
            _ => {
                set(b, 0x8000, 8, p[1], false);
                set(b, 0xA000, 8, p[2], false);
                set(b, 0xC000, 8, p[3], false);
                set(b, 0xE000, 8, p[4], true);
            }
        }
    }
    fn update_chr(&mut self, b: &mut Board, force: bool) {
        if !self.tall_sprites {
            self.last_chr_high = false;
        }
        let a = !self.tall_sprites
            || (32..40).contains(&self.tile) && self.in_frame
            || !self.in_frame && !self.last_chr_high;
        if !force && a == self.using_a {
            return;
        }
        self.using_a = a;
        let kb = 8 >> self.chr_mode;
        for i in 0..8 / kb {
            let last = (i + 1) * kb - 1;
            let n = self.chr[if a { last } else { 8 + (last & 3) }];
            b.chr((i * kb * 0x400) as u16, kb, n as i32);
        }
    }
    fn update_nt(&self, b: &mut Board) {
        for i in 0..4 {
            let n = self.nt_map >> (i * 2) & 3;
            b.nt_vram(i, n.min(1) as u32);
        }
    }
    fn nt_source(&self, addr: u16) -> u8 {
        self.nt_map >> ((addr >> 10 & 3) * 2) & 3
    }
    fn scanline(&mut self, b: &mut Board, addr: u16) {
        if self.same >= 2 {
            if !self.in_frame && !self.need_frame {
                self.need_frame = true;
                self.line = 0;
            } else {
                self.line = self.line.wrapping_add(1);
                if self.line == self.irq_target {
                    self.irq_pending = true;
                    b.irq = self.irq_on;
                }
            }
        } else if (0x2000..0x3000).contains(&addr) && addr == self.last_addr {
            self.same += 1;
            if self.same >= 2 {
                self.tile = 0;
            }
        }
        if addr != self.last_addr {
            self.same = 0;
        }
    }
    fn chr4k(&self, b: &Board, bank: i32, addr: u16) -> u8 {
        b.chr_byte(bank * 4 + (addr >> 10 & 3) as i32, addr)
    }
}
impl Mapper for Mmc5 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.hooks.cpu_read = true;
        b.hooks.ppu_read = true;
        b.hooks.audio = true;
        self.update_prg(b);
        self.update_chr(b, true);
        self.update_nt(b);
    }
    fn spy_ppu_write(&mut self, b: &mut Board, reg: u16, v: u8) {
        match reg {
            0 => {
                self.tall_sprites = v & 0x20 != 0;
                self.update_chr(b, false);
            }
            1 if v & 0x18 == 0 => {
                self.in_frame = false;
                self.need_frame = false;
                self.update_chr(b, false);
            }
            _ => {}
        }
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr {
            0x5000..=0x5007 => self.pulse[(addr >> 2 & 1) as usize].write(addr, v),
            0x5010 => self.pcm_read = v & 1 != 0,
            0x5011 if !self.pcm_read && v != 0 => self.pcm = v,
            0x5015 => {
                self.pulse[0].enable(v & 1 != 0);
                self.pulse[1].enable(v & 2 != 0);
            }
            0x5100 => {
                self.prg_mode = v & 3;
                self.update_prg(b);
            }
            0x5101 => {
                self.chr_mode = v & 3;
                self.update_chr(b, true);
            }
            0x5102 | 0x5103 => {
                self.protect[(addr & 1) as usize] = v & 3;
                self.update_prg(b);
            }
            0x5104 => self.ex_mode = v & 3,
            0x5105 => {
                self.nt_map = v;
                self.update_nt(b);
            }
            0x5106 => self.fill[0] = v,
            0x5107 => self.fill[1] = (v & 3) * 0x55,
            0x5113..=0x5117 => {
                self.prg[(addr - 0x5113) as usize] = v;
                self.update_prg(b);
            }
            0x5120..=0x512B => {
                self.chr[(addr - 0x5120) as usize] = v as u16 | (self.chr_hi as u16) << 8;
                self.last_chr_high = addr >= 0x5128;
                self.update_chr(b, true);
            }
            0x5130 => self.chr_hi = v & 3,
            0x5200..=0x5202 => self.split[(addr & 3) as usize] = v,
            0x5203 => self.irq_target = v,
            0x5204 => {
                self.irq_on = v & 0x80 != 0;
                b.irq = self.irq_on && self.irq_pending;
            }
            0x5205 | 0x5206 => self.mul[(addr - 0x5205) as usize] = v,
            0x5C00..=0x5FFF => {
                let v = if self.ex_mode < 2 && !self.in_frame { 0 } else { v };
                if self.ex_mode != 3 {
                    self.ex[(addr & 0x3FF) as usize] = v;
                }
            }
            _ => {}
        }
    }
    fn read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        match addr {
            0x5010 => {
                b.irq &= !self.pcm_read;
                Some(self.pcm_read as u8)
            }
            0x5015 => Some(self.pulse[0].active() as u8 | (self.pulse[1].active() as u8) << 1),
            0x5204 => {
                let r = (self.in_frame as u8) << 6 | (self.irq_pending as u8) << 7;
                self.irq_pending = false;
                b.irq = false;
                Some(r)
            }
            0x5205 => Some((self.mul[0] as u16 * self.mul[1] as u16) as u8),
            0x5206 => Some((self.mul[0] as u16 * self.mul[1] as u16 >> 8) as u8),
            0x5C00..=0x5FFF if self.ex_mode >= 2 => Some(self.ex[(addr & 0x3FF) as usize]),
            0x8000..=0xBFFF if self.pcm_read => {
                let v = b.read_prg(addr);
                if v != 0 {
                    self.pcm = v;
                }
                Some(v)
            }
            // Le vecteur NMI signale la fin de l'image.
            0xFFFA | 0xFFFB => {
                self.in_frame = false;
                self.need_frame = false;
                self.line = 0;
                self.irq_pending = false;
                b.irq = false;
                None
            }
            _ => None,
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.idle > 0 {
            self.idle -= 1;
            if self.idle == 0 {
                self.in_frame = false;
                self.update_chr(b, true);
            }
        }
        // Enveloppes et longueurs battent à 240 Hz fixes.
        self.env_timer += 1;
        if self.env_timer >= 7457 {
            self.env_timer = 0;
            for p in &mut self.pulse {
                p.quarter();
                p.half();
            }
        }
        self.odd = !self.odd;
        if self.odd {
            for p in &mut self.pulse {
                p.settle();
                p.clock();
            }
        }
    }
    fn audio(&mut self) -> f32 {
        -((self.pulse[0].out + self.pulse[1].out) as f32) * 0.0086 - self.pcm as f32 * 0.00235
    }
    fn ppu_read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        let nt = (0x2000..0x3000).contains(&addr) && addr & 0x3FF < 0x3C0;
        if nt {
            self.tile = self.tile.wrapping_add(1);
            if self.need_frame {
                self.need_frame = false;
                self.in_frame = true;
            }
            if self.in_frame {
                self.update_chr(b, false);
            }
        }
        self.scanline(b, addr);
        self.idle = 3;
        self.last_addr = addr;

        if self.ex_mode < 2 && self.in_frame {
            if self.split[0] & 0x80 != 0 {
                let line = if self.tile >= 41 { self.line as u16 + 1 } else { self.line as u16 };
                let y = (line + self.split[1] as u16) % 240;
                let col = (self.tile + 2) % 42;
                if addr >= 0x2000 {
                    if nt {
                        let right = self.split[0] & 0x40 != 0;
                        if col == 0 {
                            self.in_split = !right;
                        }
                        if col == self.split[0] & 0x1F && self.tile < 42 {
                            self.in_split = !self.in_split;
                        } else if col > 32 {
                            self.in_split = false;
                        }
                        if self.in_split {
                            self.split_tile = (y & 0xF8) << 2 | col as u16 & 0x1F;
                            return Some(self.ex[self.split_tile as usize & 0x3FF]);
                        }
                    } else if self.in_split {
                        let t = self.split_tile;
                        let at = self.ex[(0x3C0 | (t & 0x380) >> 4 | (t & 0x1F) >> 2) as usize];
                        return Some((at >> (t >> 4 & 4 | t & 2) & 3) * 0x55);
                    }
                } else if self.in_split {
                    return Some(self.chr4k(b, self.split[2] as i32, addr & !7 | y & 7));
                }
            }
            if self.ex_mode == 1 && !(32..40).contains(&self.tile) {
                if nt {
                    self.ex_tile = addr & 0x3FF;
                    self.ex_left = 3;
                } else if self.ex_left > 0 {
                    self.ex_left -= 1;
                    let e = self.ex[self.ex_tile as usize];
                    if self.ex_left == 2 {
                        self.ex_bank = e as i32 & 0x3F | (self.chr_hi as i32) << 6;
                        return Some((e >> 6) * 0x55);
                    }
                    return Some(self.chr4k(b, self.ex_bank, addr));
                }
            }
        }
        if addr >= 0x2000 {
            match self.nt_source(addr) {
                2 => return Some(if self.ex_mode < 2 { self.ex[(addr & 0x3FF) as usize] } else { 0 }),
                3 => return Some(self.fill[(addr & 0x3FF >= 0x3C0) as usize]),
                _ => {}
            }
        }
        None
    }
    fn state(&mut self, s: &mut State) {
        s.bytes(&mut self.ex[..]);
        persist!(s; self.prg_mode, self.chr_mode, self.protect, self.ex_mode, self.nt_map, self.fill, self.prg,
            self.chr, self.chr_hi, self.last_chr_high, self.using_a, self.tall_sprites, self.split, self.mul,
            self.irq_target, self.irq_on, self.irq_pending, self.line, self.in_frame, self.need_frame, self.idle,
            self.last_addr, self.same, self.tile, self.ex_tile, self.ex_left, self.ex_bank, self.in_split,
            self.split_tile, self.pulse, self.pcm, self.pcm_read, self.env_timer, self.odd);
        self.chr_mode &= 3;
        self.ex_tile &= 0x3FF;
    }
}
