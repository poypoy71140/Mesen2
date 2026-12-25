//! Circuits VRC de Konami.

use crate::board::{Board, Mirror};
use crate::cart::Mapper;
use crate::state::State;
use crate::{persist, stateful};

stateful! {
    /// Compteur d'interruption commun aux VRC4, VRC6 et VRC7.
    #[derive(Default)]
    struct VrcIrq { latch: u8, count: u8, scale: i32, on: bool, again: bool, cycles: bool }
}
impl VrcIrq {
    fn control(&mut self, b: &mut Board, v: u8) {
        self.again = v & 1 != 0;
        self.on = v & 2 != 0;
        self.cycles = v & 4 != 0;
        if self.on {
            self.count = self.latch;
            self.scale = 341;
        }
        b.irq = false;
    }
    fn ack(&mut self, b: &mut Board) {
        self.on = self.again;
        b.irq = false;
    }
    #[inline]
    fn clock(&mut self, b: &mut Board) {
        if !self.on {
            return;
        }
        self.scale -= 3;
        if self.cycles || self.scale <= 0 {
            if self.count == 0xFF {
                self.count = self.latch;
                b.irq = true;
            } else {
                self.count += 1;
            }
            self.scale += 341;
        }
    }
}

// --- VRC1 ---

#[derive(Default)]
pub struct Vrc1 {
    chr: [u8; 2],
    hi: u8,
}
impl Mapper for Vrc1 {
    fn init(&mut self, b: &mut Board) {
        b.prg(0xE000, 8, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr >> 12 {
            0x8 => b.prg(0x8000, 8, v as i32 & 15),
            0xA => b.prg(0xA000, 8, v as i32 & 15),
            0xC => b.prg(0xC000, 8, v as i32 & 15),
            0x9 => {
                b.mirror_vh(v & 1 != 0);
                self.hi = v;
            }
            0xE => self.chr[0] = v & 15,
            0xF => self.chr[1] = v & 15,
            _ => return,
        }
        b.chr(0, 4, (self.hi as i32 & 2) << 3 | self.chr[0] as i32);
        b.chr(0x1000, 4, (self.hi as i32 & 4) << 2 | self.chr[1] as i32);
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.chr, self.hi);
    }
}

// --- VRC2 et VRC4 ---

pub struct Vrc24 {
    id: u16,
    vrc2: bool,
    /// Lignes d'adresse reliées à A0 et A1 selon la carte.
    a0: u16,
    a1: u16,
    prg: [u8; 2],
    swap: bool,
    chr: [u16; 8],
    irq: VrcIrq,
    latch: u8,
}
impl Vrc24 {
    pub fn new(id: u16, sub: u8) -> Self {
        // Sans sous-type connu, on relie les lignes de toutes les variantes possibles.
        let (a0, a1, vrc2) = match (id, sub) {
            (21, 1) => (0x02, 0x04, false),
            (21, 2) => (0x40, 0x80, false),
            (21, _) => (0x42, 0x84, false),
            (22, _) => (0x02, 0x01, true),
            (23, 1) => (0x01, 0x02, false),
            (23, 2) => (0x04, 0x08, false),
            (23, 3) => (0x01, 0x02, true),
            (23, _) => (0x05, 0x0A, false),
            (25, 1) => (0x02, 0x01, false),
            (25, 2) => (0x08, 0x04, false),
            (25, 3) => (0x02, 0x01, true),
            (25, _) => (0x0A, 0x05, false),
            _ => (0x01, 0x02, false),
        };
        Vrc24 { id, vrc2, a0, a1, prg: [0; 2], swap: false, chr: [0; 8], irq: VrcIrq::default(), latch: 0 }
    }
    fn update(&self, b: &mut Board) {
        b.prg(if self.swap { 0xC000 } else { 0x8000 }, 8, self.prg[0] as i32);
        b.prg(0xA000, 8, self.prg[1] as i32);
        b.prg(if self.swap { 0x8000 } else { 0xC000 }, 8, -2);
        b.prg(0xE000, 8, -1);
        for (i, n) in self.chr.into_iter().enumerate() {
            b.chr(i as u16 * 0x400, 1, if self.id == 22 { n >> 1 } else { n } as i32);
        }
    }
}
impl Mapper for Vrc24 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = !self.vrc2;
        // Sans RAM, la VRC2 a un verrou d'un bit utilisé comme protection.
        b.hooks.cpu_read = self.vrc2 && b.wram_len() == 0;
        self.update(b);
    }
    fn read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        (0x6000..0x7000).contains(&addr).then_some(b.open_bus & 0xFE | self.latch)
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            self.latch = v & 1;
            return;
        }
        let sub = (addr & self.a0 != 0) as u16 | ((addr & self.a1 != 0) as u16) << 1;
        match (addr >> 12, sub) {
            (0x8, _) => self.prg[0] = v & 0x1F,
            (0xA, _) => self.prg[1] = v & 0x1F,
            (0x9, 2 | 3) if !self.vrc2 => self.swap = v & 2 != 0,
            (0x9, _) => b.mirror_vhab(if self.vrc2 { v & 1 } else { v }),
            (n @ 0xB..=0xE, _) => {
                let i = ((n - 0xB) * 2 + (sub >> 1)) as usize;
                let c = &mut self.chr[i];
                *c = if sub & 1 == 0 { *c & 0x1F0 | v as u16 & 15 } else { *c & 15 | (v as u16 & 0x1F) << 4 };
            }
            (0xF, _) if self.vrc2 => {}
            (0xF, 0) => self.irq.latch = self.irq.latch & 0xF0 | v & 15,
            (0xF, 1) => self.irq.latch = self.irq.latch & 15 | v << 4,
            (0xF, 2) => self.irq.control(b, v),
            _ => self.irq.ack(b),
        }
        self.update(b);
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        self.irq.clock(b);
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.prg, self.swap, self.chr, self.irq, self.latch);
    }
}

// --- VRC3 ---

#[derive(Default)]
pub struct Vrc3 {
    latch: u16,
    count: u16,
    on: bool,
    again: bool,
    small: bool,
}
impl Mapper for Vrc3 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.prg(0xC000, 16, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr >> 12 {
            n @ 0x8..=0xB => {
                let sh = (n - 8) * 4;
                self.latch = self.latch & !(15 << sh) | (v as u16 & 15) << sh;
            }
            0xC => {
                self.again = v & 1 != 0;
                self.on = v & 2 != 0;
                self.small = v & 4 != 0;
                if self.on {
                    self.count = self.latch;
                }
                b.irq = false;
            }
            0xD => {
                b.irq = false;
                self.on = self.again;
            }
            0xF => b.prg(0x8000, 16, v as i32 & 7),
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if !self.on {
            return;
        }
        let mask = if self.small { 0xFF } else { 0xFFFF };
        if self.count & mask == mask {
            self.count = self.count & !mask | self.latch & mask;
            b.irq = true;
        } else {
            self.count += 1;
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.latch, self.count, self.on, self.again, self.small);
    }
}

// --- VRC6 ---

stateful! {
    #[derive(Default)]
    struct Vrc6Pulse { vol: u8, duty: u8, ignore: bool, freq: u16, on: bool, timer: u16, step: u8 }
}
impl Vrc6Pulse {
    fn write(&mut self, reg: u16, v: u8) {
        match reg {
            0 => {
                self.vol = v & 15;
                self.duty = v >> 4 & 7;
                self.ignore = v & 0x80 != 0;
            }
            1 => self.freq = self.freq & 0xF00 | v as u16,
            _ => {
                self.freq = self.freq & 0xFF | (v as u16 & 15) << 8;
                self.on = v & 0x80 != 0;
                if !self.on {
                    self.step = 0;
                }
            }
        }
    }
    fn clock(&mut self, shift: u8) {
        if self.on {
            if self.timer == 0 {
                self.timer = self.freq >> shift;
                self.step = (self.step + 1) & 15;
            } else {
                self.timer -= 1;
            }
        }
    }
    fn out(&self) -> u8 {
        if self.on && (self.ignore || self.step <= self.duty) { self.vol } else { 0 }
    }
}

stateful! {
    #[derive(Default)]
    struct Vrc6Saw { rate: u8, freq: u16, on: bool, timer: u16, step: u8, acc: u8 }
}

pub struct Vrc6 {
    swap: bool,
    mode: u8,
    chr: [u8; 8],
    irq: VrcIrq,
    pulse: [Vrc6Pulse; 2],
    saw: Vrc6Saw,
    halt: bool,
    shift: u8,
}
impl Vrc6 {
    pub fn new(id: u16) -> Self {
        Vrc6 {
            swap: id == 26,
            mode: 0,
            chr: [0; 8],
            irq: VrcIrq::default(),
            pulse: Default::default(),
            saw: Vrc6Saw::default(),
            halt: false,
            shift: 0,
        }
    }
    fn update(&self, b: &mut Board) {
        let c = self.chr.map(|v| v as i32);
        let layout: [i32; 8] = match self.mode & 3 {
            0 => c,
            1 => [c[0] & !1, c[0] | 1, c[1] & !1, c[1] | 1, c[2] & !1, c[2] | 1, c[3] & !1, c[3] | 1],
            _ => [c[0], c[1], c[2], c[3], c[4] & !1, c[4] | 1, c[5] & !1, c[5] | 1],
        };
        layout.into_iter().enumerate().for_each(|(i, n)| b.chr(i as u16 * 0x400, 1, n));
        b.mirror_vhab(self.mode >> 2 & 3);
        b.wram_access(0, self.mode & 0x80 != 0, true);
    }
}
impl Mapper for Vrc6 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.hooks.audio = true;
        b.prg(0xE000, 8, -1);
        self.update(b);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            return;
        }
        let mut r = addr & 3;
        if self.swap {
            r = (r & 1) << 1 | r >> 1;
        }
        match (addr >> 12, r) {
            (0x8, _) => b.prg(0x8000, 16, v as i32 & 15),
            (0x9, 3) => {
                self.halt = v & 1 != 0;
                self.shift = if v & 4 != 0 { 8 } else if v & 2 != 0 { 4 } else { 0 };
            }
            (0x9, _) => self.pulse[0].write(r, v),
            (0xA, 0..=2) => self.pulse[1].write(r, v),
            (0xB, 0) => self.saw.rate = v & 0x3F,
            (0xB, 1) => self.saw.freq = self.saw.freq & 0xF00 | v as u16,
            (0xB, 2) => {
                self.saw.freq = self.saw.freq & 0xFF | (v as u16 & 15) << 8;
                self.saw.on = v & 0x80 != 0;
                if !self.saw.on {
                    self.saw.acc = 0;
                    self.saw.step = 0;
                }
            }
            (0xB, 3) => {
                self.mode = v;
                self.update(b);
            }
            (0xC, _) => b.prg(0xC000, 8, v as i32 & 0x1F),
            (n @ (0xD | 0xE), _) => {
                self.chr[((n - 0xD) * 4 + r) as usize] = v;
                self.update(b);
            }
            (0xF, 0) => self.irq.latch = v,
            (0xF, 1) => self.irq.control(b, v),
            (0xF, 2) => self.irq.ack(b),
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        self.irq.clock(b);
        if self.halt {
            return;
        }
        self.pulse[0].clock(self.shift);
        self.pulse[1].clock(self.shift);
        let s = &mut self.saw;
        if s.on {
            if s.timer == 0 {
                s.timer = s.freq >> self.shift;
                s.step = (s.step + 1) % 14;
                if s.step == 0 {
                    s.acc = 0;
                } else if s.step & 1 == 0 {
                    s.acc = s.acc.wrapping_add(s.rate);
                }
            } else {
                s.timer -= 1;
            }
        }
    }
    fn audio(&mut self) -> f32 {
        -((self.pulse[0].out() + self.pulse[1].out() + (self.saw.acc >> 3)) as f32) * 0.015
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.mode, self.chr, self.irq, self.pulse, self.saw, self.halt, self.shift);
        self.shift &= 15;
    }
}

// --- VRC7 (sans sa puce FM pour l'instant) ---

#[derive(Default)]
pub struct Vrc7 {
    irq: VrcIrq,
}
impl Mapper for Vrc7 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.prg(0xE000, 8, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            return;
        }
        let odd = addr & 0x18 != 0;
        match (addr >> 12, odd) {
            (0x8, false) => b.prg(0x8000, 8, v as i32 & 0x3F),
            (0x8, true) => b.prg(0xA000, 8, v as i32 & 0x3F),
            (0x9, false) => b.prg(0xC000, 8, v as i32 & 0x3F),
            (0x9, true) => {}
            (n @ 0xA..=0xD, _) => b.chr(((n - 0xA) * 2 + odd as u16) * 0x400, 1, v as i32),
            (0xE, false) => {
                b.set_mirror([Mirror::Vertical, Mirror::Horizontal, Mirror::ScreenA, Mirror::ScreenB][(v & 3) as usize]);
                b.wram_access(0, v & 0x80 != 0, true);
            }
            (0xE, true) => self.irq.latch = v,
            (0xF, false) => self.irq.control(b, v),
            _ => self.irq.ack(b),
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        self.irq.clock(b);
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.irq);
    }
}
