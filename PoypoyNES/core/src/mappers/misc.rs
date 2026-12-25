//! Circuits de Bandai, Namco, Sunsoft, Irem, Jaleco, Taito, Tengen et divers.

use super::mmc3::A12;
use crate::board::{Board, Mirror};
use crate::cart::Mapper;
use crate::state::State;
use crate::{persist, stateful};

// --- Mémoire série 24C01 / 24C02 (sauvegardes Bandai) ---

stateful! {
    #[derive(Default)]
    struct Eeprom {
        data: Vec<u8>, phase: u8, next: u8, chip: u8, addr: u8, byte: u8, bits: u8, out: bool, scl: bool, sda: bool,
    }
}
const IDLE: u8 = 0;
const CHIP: u8 = 1;
const ADDR: u8 = 2;
const READ: u8 = 3;
const WRITE: u8 = 4;
const ACK: u8 = 5;
const WAIT: u8 = 6;
impl Eeprom {
    fn new(size: usize) -> Self {
        Eeprom { data: vec![0; size], ..Default::default() }
    }
    fn small(&self) -> bool {
        self.data.len() == 128
    }
    fn slot(&self) -> usize {
        self.addr as usize & (self.data.len() - 1)
    }
    fn write(&mut self, scl: bool, sda: bool) {
        let (p_scl, p_sda) = (self.scl, self.sda);
        self.scl = scl;
        self.sda = sda;
        if p_scl && scl && sda != p_sda {
            // Front des données pendant que l'horloge est haute : début ou fin.
            self.phase = if sda { IDLE } else if self.small() { ADDR } else { CHIP };
            self.bits = 0;
            self.out = true;
        } else if scl && !p_scl {
            // La 24C01 envoie le bit faible d'abord, la 24C02 le bit fort.
            let pos = if self.small() { self.bits & 7 } else { 7 - (self.bits & 7) };
            match self.phase {
                CHIP | ADDR | WRITE if self.bits < 8 => {
                    let t = match self.phase {
                        CHIP => &mut self.chip,
                        ADDR => &mut self.addr,
                        _ => &mut self.byte,
                    };
                    *t = *t & !(1 << pos) | (sda as u8) << pos;
                    self.bits += 1;
                }
                READ if self.bits < 8 => {
                    self.out = self.byte >> pos & 1 != 0;
                    self.bits += 1;
                }
                ACK => self.out = false,
                WAIT => {
                    if sda == self.small() {
                        self.next = if self.small() { IDLE } else { READ };
                        self.byte = self.data[self.slot()];
                    }
                }
                _ => {}
            }
        } else if !scl && p_scl {
            match self.phase {
                CHIP if self.bits == 8 => {
                    self.bits = 0;
                    self.out = true;
                    if self.chip & 0xA0 == 0xA0 {
                        self.phase = ACK;
                        self.next = if self.chip & 1 != 0 { READ } else { ADDR };
                        self.byte = self.data[self.slot()];
                    } else {
                        self.phase = IDLE;
                    }
                }
                ADDR if self.bits == 8 => {
                    self.bits = 0;
                    self.phase = ACK;
                    self.out = true;
                    self.next = WRITE;
                    if self.small() {
                        let read = self.addr & 0x80 != 0;
                        self.addr &= 0x7F;
                        if read {
                            self.next = READ;
                            self.byte = self.data[self.slot()];
                        }
                    }
                }
                READ if self.bits == 8 => {
                    self.phase = WAIT;
                    self.addr = self.addr.wrapping_add(1);
                }
                WRITE if self.bits == 8 => {
                    let i = self.slot();
                    self.data[i] = self.byte;
                    self.bits = 0;
                    self.phase = ACK;
                    self.out = true;
                    self.next = if self.small() { IDLE } else { WRITE };
                    self.addr = self.addr.wrapping_add(1);
                }
                ACK | WAIT => {
                    self.phase = self.next;
                    self.bits = 0;
                    self.out = true;
                }
                _ => {}
            }
        }
    }
}

// --- Bandai FCG / LZ93D50 : 16, 153, 157, 159 ---

pub struct Bandai {
    id: u16,
    chr: [u8; 8],
    prg: u8,
    count: u16,
    latch: u16,
    on: bool,
    rom: Option<Eeprom>,
}
impl Bandai {
    pub fn new(id: u16, sub: u8) -> Self {
        let rom = match id {
            159 => Some(Eeprom::new(128)),
            16 if sub != 4 => Some(Eeprom::new(256)),
            157 => Some(Eeprom::new(256)),
            _ => None,
        };
        Bandai { id, chr: [0; 8], prg: 0, count: 0, latch: 0, on: false, rom }
    }
    pub fn load(&mut self, save: &[u8]) {
        if let Some(e) = &mut self.rom {
            let n = e.data.len().min(save.len());
            e.data[..n].copy_from_slice(&save[..n]);
        }
    }
    fn update(&self, b: &mut Board) {
        let big = self.id == 153 || b.prg_len() >= 0x80000;
        let outer = if big { self.chr.iter().fold(0, |a, c| a | c & 1) as i32 * 16 } else { 0 };
        b.prg(0x8000, 16, outer | self.prg as i32);
        b.prg(0xC000, 16, outer | 15);
        if !big && self.id != 157 && b.has_chr_rom() {
            (0..8).for_each(|i| b.chr(i as u16 * 0x400, 1, self.chr[i] as i32));
        }
    }
}
impl Mapper for Bandai {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.hooks.cpu_read = self.id != 153;
        self.update(b);
    }
    fn read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        let bit = self.rom.as_ref().is_some_and(|e| e.out);
        (0x6000..0x8000).contains(&addr).then_some(b.open_bus & 0xE7 | (bit as u8) << 4)
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        let low = (0x6000..0x8000).contains(&addr);
        let ok = match (self.id, b.submapper) {
            (16, 4) => low,
            (16, 5) => addr >= 0x8000,
            (16, _) => addr >= 0x6000,
            _ => addr >= 0x8000,
        };
        if !ok {
            return;
        }
        let direct = self.id == 16 && b.submapper == 4;
        match addr & 15 {
            i @ 0..=7 => {
                self.chr[i as usize] = v;
                self.update(b);
            }
            8 => {
                self.prg = v & 15;
                self.update(b);
            }
            9 => b.mirror_vhab(v),
            10 => {
                self.on = v & 1 != 0;
                if !direct {
                    self.count = self.latch;
                }
                b.irq = false;
            }
            i @ (11 | 12) => {
                let t = if direct { &mut self.count } else { &mut self.latch };
                *t = if i == 11 { *t & 0xFF00 | v as u16 } else { *t & 0xFF | (v as u16) << 8 };
            }
            13 if self.id == 153 => b.wram_access(0, v & 0x20 != 0, true),
            13 => {
                if let Some(e) = &mut self.rom {
                    e.write(v & 0x20 != 0, v & 0x40 != 0);
                }
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.on {
            b.irq |= self.count == 0;
            self.count = self.count.wrapping_sub(1);
        }
    }
    fn save_data(&self) -> Option<Vec<u8>> {
        self.rom.as_ref().map(|e| e.data.clone())
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.chr, self.prg, self.count, self.latch, self.on);
        if let Some(e) = &mut self.rom {
            persist!(s; *e);
        }
    }
}

// --- Namco 163, 175 et 340 : 19 et 210 ---

pub struct Namco {
    id: u16,
    ram: [u8; 128],
    pos: u8,
    inc: bool,
    mute: bool,
    tick: u8,
    chan: u8,
    out: [i16; 8],
    level: f32,
    irq: u16,
    protect: u8,
    nt_off: [bool; 2],
    /// 1 = Namco 175, 2 = Namco 340 (mapper 210).
    kind: u8,
}
impl Namco {
    pub fn new(id: u16, sub: u8) -> Self {
        Namco {
            id,
            ram: [0; 128],
            pos: 0,
            inc: false,
            mute: false,
            tick: 0,
            chan: 7,
            out: [0; 8],
            level: 0.0,
            irq: 0,
            protect: 0,
            nt_off: [false; 2],
            kind: if id == 210 { sub } else { 0 },
        }
    }
    pub fn load(&mut self, save: &[u8]) {
        if save.len() >= 128 {
            self.ram.copy_from_slice(&save[save.len() - 128..]);
        }
    }
    fn channels(&self) -> u8 {
        (self.ram[0x7F] >> 4 & 7) + 1
    }
    fn sound(&mut self) {
        let r = 0x40 + self.chan as usize * 8;
        let m = &mut self.ram;
        let freq = (m[r + 4] as u32 & 3) << 16 | (m[r + 2] as u32) << 8 | m[r] as u32;
        let len = 256 - (m[r + 4] as u32 & 0xFC);
        let phase = ((m[r + 5] as u32) << 16 | (m[r + 3] as u32) << 8 | m[r + 1] as u32) + freq;
        let phase = phase % (len << 16);
        let p = (phase >> 16) as u8;
        (m[r + 5], m[r + 3], m[r + 1]) = (p, (phase >> 8) as u8, phase as u8);
        let at = p.wrapping_add(m[r + 6]);
        let sample = m[at as usize / 2] >> ((at & 1) * 4) & 15;
        self.out[self.chan as usize] = (sample as i16 - 8) * (m[r + 7] & 15) as i16;
        let n = self.channels();
        let sum: i16 = self.out[8 - n as usize..].iter().sum();
        self.level = sum as f32 / n as f32 * 0.004;
        self.chan = if self.chan <= 8 - n { 7 } else { self.chan - 1 };
    }
}
impl Mapper for Namco {
    fn init(&mut self, b: &mut Board) {
        b.prg(0xE000, 8, -1);
        if self.id == 19 {
            b.hooks.cpu_clock = true;
            b.hooks.cpu_read = true;
            b.hooks.audio = true;
        }
    }
    fn read(&mut self, _b: &mut Board, addr: u16) -> Option<u8> {
        match addr & 0xF800 {
            0x4800 => {
                let v = self.ram[self.pos as usize];
                if self.inc {
                    self.pos = (self.pos + 1) & 0x7F;
                }
                Some(v)
            }
            0x5000 => Some(self.irq as u8),
            0x5800 => Some((self.irq >> 8) as u8),
            _ => None,
        }
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        let n163 = self.id == 19;
        let slot = |a: u16| (a - 0x8000) >> 11;
        match addr & 0xF800 {
            0x4800 if n163 => {
                self.ram[self.pos as usize] = v;
                if self.inc {
                    self.pos = (self.pos + 1) & 0x7F;
                }
            }
            0x5000 if n163 => {
                self.irq = self.irq & 0xFF00 | v as u16;
                b.irq = false;
            }
            0x5800 if n163 => {
                self.irq = self.irq & 0xFF | (v as u16) << 8;
                b.irq = false;
            }
            0x8000..=0xBFFF => {
                let i = slot(addr);
                // $E0 et plus : la RAM vidéo de la console sert de graphismes.
                b.chr(i * 0x400, 1, v as i32);
                if n163 && v >= 0xE0 && !self.nt_off[(i >> 2) as usize] {
                    b.chr_vram(i as usize, v as u32 & 1);
                }
            }
            0xC000..=0xDFFF if n163 => {
                let i = (slot(addr) - 8) as usize;
                if v >= 0xE0 { b.nt_vram(i, v as u32 & 1) } else { b.nt_chr(i, v as i32) }
            }
            0xC000 if self.kind != 2 => b.wram_access(0, true, v & 1 != 0),
            0xE000 => {
                b.prg(0x8000, 8, v as i32 & 0x3F);
                if n163 {
                    self.mute = v & 0x40 != 0;
                    if self.mute {
                        self.level = 0.0;
                    }
                } else if self.kind != 1 {
                    b.set_mirror(match v >> 6 {
                        0 => Mirror::ScreenA,
                        1 => Mirror::Vertical,
                        2 => Mirror::Horizontal,
                        _ => Mirror::ScreenB,
                    });
                }
            }
            0xE800 => {
                b.prg(0xA000, 8, v as i32 & 0x3F);
                self.nt_off = [v & 0x40 != 0, v & 0x80 != 0];
            }
            0xF000 => b.prg(0xC000, 8, v as i32 & 0x3F),
            0xF800 if n163 => {
                self.pos = v & 0x7F;
                self.inc = v & 0x80 != 0;
                self.protect = v;
                b.wram_access(0, true, v & 0xF0 == 0x40);
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.irq & 0x8000 != 0 && self.irq != 0xFFFF {
            self.irq += 1;
            b.irq |= self.irq == 0xFFFF;
        }
        if !self.mute {
            self.tick += 1;
            if self.tick >= 15 {
                self.tick = 0;
                self.sound();
            }
        }
    }
    fn audio(&mut self) -> f32 {
        self.level
    }
    fn extra_save(&self) -> &[u8] {
        if self.id == 19 { &self.ram } else { &[] }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.ram, self.pos, self.inc, self.mute, self.tick, self.chan, self.out, self.level, self.irq,
            self.protect, self.nt_off);
        self.pos &= 0x7F;
        self.chan &= 7;
        if !self.level.is_finite() {
            self.level = 0.0;
        }
    }
}

// --- Sunsoft-3, Sunsoft-4 et FME-7 / 5B ---

#[derive(Default)]
pub struct Sunsoft3 {
    count: u16,
    second: bool,
    on: bool,
}
impl Mapper for Sunsoft3 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.prg(0xC000, 16, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr & 0xF800 {
            a @ (0x8800 | 0x9800 | 0xA800 | 0xB800) => b.chr((a - 0x8800 >> 12) * 0x800, 2, v as i32),
            0xC800 => {
                self.count = if self.second { self.count & 0xFF00 | v as u16 } else { self.count & 0xFF | (v as u16) << 8 };
                self.second = !self.second;
            }
            0xD800 => {
                self.on = v & 0x10 != 0;
                self.second = false;
                b.irq = false;
            }
            0xE800 => b.mirror_vhab(v),
            0xF800 => b.prg(0x8000, 16, v as i32),
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.on {
            self.count = self.count.wrapping_sub(1);
            if self.count == 0xFFFF {
                self.on = false;
                b.irq = true;
            }
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.count, self.second, self.on);
    }
}

#[derive(Default)]
pub struct Sunsoft4 {
    nt: [u8; 2],
    mode: u8,
}
impl Mapper for Sunsoft4 {
    fn init(&mut self, b: &mut Board) {
        b.prg(0xC000, 16, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr >> 12 {
            n @ 0x8..=0xB => return b.chr((n - 8) * 0x800, 2, v as i32),
            n @ (0xC | 0xD) => self.nt[n as usize & 1] = v | 0x80,
            0xE => self.mode = v,
            0xF => {
                b.prg(0x8000, 16, v as i32 & 15);
                return b.wram_access(0, v & 0x10 != 0, true);
            }
            _ => return,
        }
        b.mirror_vhab(self.mode);
        if self.mode & 0x10 != 0 {
            // Les tables de noms viennent de la ROM graphique.
            for i in 0..4 {
                let page = match self.mode & 3 {
                    0 => i & 1,
                    1 => i >> 1,
                    n => n as usize & 1,
                };
                b.nt_chr(i, self.nt[page] as i32);
            }
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.nt, self.mode);
    }
}

pub struct Fme7 {
    cmd: u8,
    count: u16,
    irq_on: bool,
    count_on: bool,
    reg: u8,
    snd: [u8; 16],
    timer: [u16; 3],
    step: [u8; 3],
    noise_timer: u8,
    noise: u32,
    env_timer: u32,
    env_step: u8,
    env_hold: bool,
    env_up: bool,
    prescale: u8,
    level: f32,
    /// 32 niveaux de 1,5 dB.
    volume: [f32; 32],
}
impl Default for Fme7 {
    fn default() -> Self {
        let mut volume = [0.0; 32];
        for (i, v) in volume.iter_mut().enumerate().skip(1) {
            // Même volume que la voie carrée de la console au niveau maximal.
            *v = 0.53 * 10f32.powf((i as f32 - 31.0) * 1.5 / 20.0);
        }
        Fme7 {
            cmd: 0,
            count: 0,
            irq_on: false,
            count_on: false,
            reg: 0,
            snd: [0; 16],
            timer: [0; 3],
            step: [0; 3],
            noise_timer: 0,
            noise: 1,
            env_timer: 0,
            env_step: 0,
            env_hold: true,
            env_up: false,
            prescale: 0,
            level: 0.0,
            volume,
        }
    }
}
impl Fme7 {
    fn sound(&mut self) {
        let mix = self.snd[7];
        for i in 0..3 {
            let period = (self.snd[i * 2] as u16 | (self.snd[i * 2 + 1] as u16 & 15) << 8).max(1);
            self.timer[i] += 1;
            if self.timer[i] >= period {
                self.timer[i] = 0;
                self.step[i] ^= 1;
            }
        }
        self.noise_timer += 1;
        if self.noise_timer >= (self.snd[6] & 0x1F).max(1) * 2 {
            self.noise_timer = 0;
            let bit = (self.noise ^ self.noise >> 3) & 1;
            self.noise = self.noise >> 1 | bit << 16;
        }
        if !self.env_hold {
            self.env_timer += 1;
            if self.env_timer >= (self.snd[11] as u32 | (self.snd[12] as u32) << 8).max(1) {
                self.env_timer = 0;
                self.env_step += 1;
                if self.env_step == 32 {
                    let shape = self.snd[13];
                    let (cont, alt, hold) = (shape & 8 != 0, shape & 2 != 0, shape & 1 != 0);
                    if !cont || hold {
                        self.env_hold = true;
                        self.env_step = 31;
                        self.env_up = if cont { self.env_up != alt } else { false };
                    } else {
                        self.env_step = 0;
                        self.env_up ^= alt;
                    }
                }
            }
        }
        let env = if self.env_up { self.env_step } else { 31 - self.env_step };
        let mut sum = 0.0;
        for i in 0..3 {
            let tone = self.step[i] != 0 || mix >> i & 1 != 0;
            let noise = self.noise & 1 != 0 || mix >> (i + 3) & 1 != 0;
            if tone && noise {
                let v = self.snd[8 + i];
                let n = if v & 0x10 != 0 { env } else if v & 15 == 0 { 0 } else { (v & 15) * 2 + 1 };
                sum += self.volume[n as usize];
            }
        }
        self.level = sum;
    }
}
impl Mapper for Fme7 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.prg(0xE000, 8, -1);
        b.prg(0x6000, 8, 0);
        if b.battery {
            b.wram(0);
        }
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr & 0xE000 {
            0x8000 => self.cmd = v & 15,
            0xA000 => match self.cmd {
                n @ 0..=7 => b.chr(n as u16 * 0x400, 1, v as i32),
                8 if v & 0x40 == 0 => b.prg(0x6000, 8, v as i32 & 0x3F),
                8 => b.wram_access(v as i32 & 0x3F, v & 0x80 != 0, true),
                n @ 9..=11 => b.prg(0x8000 + (n as u16 - 9) * 0x2000, 8, v as i32 & 0x3F),
                12 => b.mirror_vhab(v),
                13 => {
                    self.irq_on = v & 1 != 0;
                    self.count_on = v & 0x80 != 0;
                    b.irq = false;
                }
                14 => self.count = self.count & 0xFF00 | v as u16,
                _ => self.count = self.count & 0xFF | (v as u16) << 8,
            },
            0xC000 => self.reg = v,
            0xE000 if self.reg < 16 => {
                b.hooks.audio = true;
                self.snd[self.reg as usize] = v;
                if self.reg == 13 {
                    self.env_step = 0;
                    self.env_timer = 0;
                    self.env_hold = false;
                    self.env_up = v & 4 != 0;
                }
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.count_on {
            self.count = self.count.wrapping_sub(1);
            if self.count == 0xFFFF && self.irq_on {
                b.irq = true;
            }
        }
        if b.hooks.audio {
            self.prescale += 1;
            if self.prescale >= 16 {
                self.prescale = 0;
                self.sound();
            }
        }
    }
    fn audio(&mut self) -> f32 {
        self.level
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.cmd, self.count, self.irq_on, self.count_on, self.reg, self.snd, self.timer, self.step,
            self.noise_timer, self.noise, self.env_timer, self.env_step, self.env_hold, self.env_up, self.prescale);
        self.env_step = self.env_step.min(31);
    }
}

// --- Irem G-101 et H-3001 ---

#[derive(Default)]
pub struct G101 {
    prg: [u8; 2],
    swap: bool,
}
impl Mapper for G101 {
    fn init(&mut self, b: &mut Board) {
        b.prg(0xC000, 16, -1);
        if b.submapper == 1 {
            b.set_mirror(Mirror::ScreenA); // Major League
        }
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr & 0xF000 {
            0x8000 => self.prg[0] = v & 0x1F,
            0xA000 => self.prg[1] = v & 0x1F,
            0x9000 => {
                if b.submapper != 1 {
                    self.swap = v & 2 != 0;
                    b.mirror_vh(v & 1 != 0);
                }
            }
            0xB000 => return b.chr((addr & 7) * 0x400, 1, v as i32),
            _ => return,
        }
        b.prg(if self.swap { 0xC000 } else { 0x8000 }, 8, self.prg[0] as i32);
        b.prg(if self.swap { 0x8000 } else { 0xC000 }, 8, -2);
        b.prg(0xA000, 8, self.prg[1] as i32);
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.prg, self.swap);
    }
}

#[derive(Default)]
pub struct H3001 {
    latch: u16,
    count: u16,
    on: bool,
}
impl Mapper for H3001 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.prg(0x8000, 8, 0);
        b.prg(0xA000, 8, 1);
        b.prg(0xC000, 16, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        match addr {
            0x8000 | 0xA000 | 0xC000 => b.prg(addr, 8, v as i32),
            0x9001 => b.mirror_vh(v & 0x80 != 0),
            0x9003 => {
                self.on = v & 0x80 != 0;
                b.irq = false;
            }
            0x9004 => {
                self.count = self.latch;
                b.irq = false;
            }
            0x9005 => self.latch = self.latch & 0xFF | (v as u16) << 8,
            0x9006 => self.latch = self.latch & 0xFF00 | v as u16,
            0xB000..=0xB007 => b.chr((addr & 7) * 0x400, 1, v as i32),
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.on && self.count > 0 {
            self.count -= 1;
            if self.count == 0 {
                self.on = false;
                b.irq = true;
            }
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.latch, self.count, self.on);
    }
}

// --- Jaleco SS88006 ---

#[derive(Default)]
pub struct Ss88006 {
    prg: [u8; 3],
    chr: [u8; 8],
    latch: [u8; 4],
    count: u16,
    ctrl: u8,
}
impl Mapper for Ss88006 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.prg(0xE000, 8, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            return;
        }
        let nib = |t: &mut u8, hi: bool| *t = if hi { *t & 15 | v << 4 } else { *t & 0xF0 | v & 15 };
        let (r, hi) = (addr & 3, addr & 1 != 0);
        match addr >> 12 {
            n @ (8 | 9) if n == 8 || r < 2 => {
                let i = ((n - 8) * 2 + (r >> 1)) as usize;
                nib(&mut self.prg[i], hi);
                b.prg(0x8000 + i as u16 * 0x2000, 8, self.prg[i] as i32);
            }
            9 if r == 2 => b.wram_access(0, v & 1 != 0, v & 2 != 0),
            n @ 0xA..=0xD => {
                let i = ((n - 0xA) * 2 + (r >> 1)) as usize;
                nib(&mut self.chr[i], hi);
                b.chr(i as u16 * 0x400, 1, self.chr[i] as i32);
            }
            0xE => self.latch[r as usize] = v & 15,
            0xF => match r {
                0 => {
                    b.irq = false;
                    self.count = self.latch.iter().rev().fold(0, |a, n| a << 4 | *n as u16);
                }
                1 => {
                    b.irq = false;
                    self.ctrl = v;
                }
                2 => b.set_mirror([Mirror::Horizontal, Mirror::Vertical, Mirror::ScreenA, Mirror::ScreenB][(v & 3) as usize]),
                _ => {}
            },
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.ctrl & 1 == 0 {
            return;
        }
        let mask: u16 = match self.ctrl {
            c if c & 8 != 0 => 0x000F,
            c if c & 4 != 0 => 0x00FF,
            c if c & 2 != 0 => 0x0FFF,
            _ => 0xFFFF,
        };
        let n = (self.count & mask).wrapping_sub(1) & mask;
        b.irq |= n == 0;
        self.count = self.count & !mask | n;
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.prg, self.chr, self.latch, self.count, self.ctrl);
    }
}

// --- Taito TC0190 / TC0690 : 33 et 48 ---

pub struct Tc0190 {
    irq: bool,
    latch: u8,
    count: u8,
    reload: bool,
    on: bool,
    delay: u8,
    a12: A12,
}
impl Tc0190 {
    pub fn new(irq: bool) -> Self {
        Tc0190 { irq, latch: 0, count: 0, reload: false, on: false, delay: 0, a12: A12::default() }
    }
}
impl Mapper for Tc0190 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.ppu_bus = self.irq;
        b.hooks.cpu_clock = self.irq;
        b.prg(0xC000, 16, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        let n = v as i32;
        match addr & 0xE003 {
            0x8000 => {
                b.prg(0x8000, 8, n & 0x3F);
                if !self.irq {
                    b.mirror_vh(v & 0x40 != 0);
                }
            }
            0x8001 => b.prg(0xA000, 8, n & 0x3F),
            0x8002 => b.chr(0, 2, n),
            0x8003 => b.chr(0x800, 2, n),
            a @ 0xA000..=0xA003 => b.chr(0x1000 + (a & 3) * 0x400, 1, n),
            _ if !self.irq => {}
            0xC000 => self.latch = !v,
            0xC001 => {
                self.count = 0;
                self.reload = true;
            }
            0xC002 => self.on = true,
            0xC003 => {
                self.on = false;
                self.delay = 0;
                b.irq = false;
            }
            0xE000 => b.mirror_vh(v & 0x40 != 0),
            _ => {}
        }
    }
    fn ppu_bus(&mut self, b: &mut Board, addr: u16) {
        if self.a12.rise(addr, b, 3) {
            if self.count == 0 || self.reload { self.count = self.latch } else { self.count -= 1 }
            self.reload = false;
            if self.count == 0 && self.on {
                self.delay = 22; // un peu plus tard que la MMC3
            }
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.delay > 0 {
            self.delay -= 1;
            b.irq |= self.delay == 0;
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.latch, self.count, self.reload, self.on, self.delay);
        self.a12.persist(s);
    }
}

// --- Taito X1-005 (80, 207) et X1-017 (82) ---

pub struct TaitoX {
    id: u16,
    chr: [u8; 6],
    swap: bool,
    ram: Vec<u8>,
    allow: [u8; 3],
}
impl TaitoX {
    pub fn new(id: u16) -> Self {
        TaitoX { id, chr: [0; 6], swap: false, ram: vec![0; if id == 82 { 0x1400 } else { 0x80 }], allow: [0; 3] }
    }
    pub fn load(&mut self, save: &[u8]) {
        let n = save.len().min(self.ram.len());
        self.ram[..n].copy_from_slice(&save[..n]);
    }
    fn ram_slot(&self, addr: u16) -> Option<usize> {
        if self.id != 82 {
            return ((0x7F00..0x8000).contains(&addr) && self.allow[0] == 0xA3).then_some(addr as usize & 0x7F);
        }
        let ok = match addr {
            0x6000..=0x67FF => self.allow[0] == 0xCA,
            0x6800..=0x6FFF => self.allow[1] == 0x69,
            0x7000..=0x73FF => self.allow[2] == 0x84,
            _ => false,
        };
        ok.then_some(addr as usize - 0x6000)
    }
}
impl Mapper for TaitoX {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_read = true;
        b.prg(0xE000, 8, -1);
    }
    fn read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        (0x6000..0x8000).contains(&addr).then(|| self.ram_slot(addr).map_or(b.open_bus, |i| self.ram[i]))
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if let Some(i) = self.ram_slot(addr) {
            self.ram[i] = v;
        }
        let n = v as i32;
        match addr {
            0x7EF0..=0x7EF5 => {
                self.chr[(addr & 7) as usize] = v;
                let inv = if self.swap { 0x1000 } else { 0 };
                let c = self.chr.map(|v| v as i32);
                b.chr(inv, 2, c[0] >> 1);
                b.chr(inv | 0x800, 2, c[1] >> 1);
                (0..4).for_each(|i| b.chr((0x1000 ^ inv) + i * 0x400, 1, c[i as usize + 2]));
                if self.id == 207 {
                    (0..4).for_each(|i| b.nt_vram(i, (self.chr[i / 2] >> 7) as u32));
                }
            }
            0x7EF6 if self.id == 82 => {
                b.mirror_vh(v & 1 == 0);
                self.swap = v & 2 != 0;
                self.write(b, 0x7EF0, self.chr[0]);
            }
            0x7EF7..=0x7EF9 if self.id == 82 => self.allow[(addr - 0x7EF7) as usize] = v,
            0x7EFA..=0x7EFC if self.id == 82 => b.prg(0x8000 + (addr - 0x7EFA) * 0x2000, 8, n >> 2),
            0x7EF6 | 0x7EF7 if self.id == 80 => b.mirror_vh(v & 1 == 0),
            0x7EF8 | 0x7EF9 => self.allow[0] = v,
            0x7EFA..=0x7EFF if self.id != 82 => b.prg(0x8000 + ((addr - 0x7EFA) >> 1) * 0x2000, 8, n),
            _ => {}
        }
    }
    fn save_data(&self) -> Option<Vec<u8>> {
        Some(self.ram.clone())
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.chr, self.swap, self.ram, self.allow);
    }
}

// --- Tengen RAMBO-1 : 64 et 158 ---

pub struct Rambo1 {
    id: u16,
    sel: u8,
    r: [u8; 16],
    latch: u8,
    count: u8,
    reload: bool,
    on: bool,
    cycles: bool,
    force: bool,
    prescale: u8,
    delay: u8,
    a12: A12,
}
impl Rambo1 {
    pub fn new(id: u16) -> Self {
        Rambo1 {
            id,
            sel: 0,
            r: [0; 16],
            latch: 0,
            count: 0,
            reload: false,
            on: false,
            cycles: false,
            force: false,
            prescale: 0,
            delay: 0,
            a12: A12::default(),
        }
    }
    fn update(&self, b: &mut Board) {
        let r = self.r.map(|v| v as i32);
        let p = if self.sel & 0x40 != 0 { [r[15], r[6], r[7]] } else { [r[6], r[7], r[15]] };
        p.into_iter().enumerate().for_each(|(i, n)| b.prg(0x8000 + i as u16 * 0x2000, 8, n));
        let inv = if self.sel & 0x80 != 0 { 4 } else { 0 };
        let full = self.sel & 0x20 != 0;
        let c = [r[0], if full { r[8] } else { r[0] + 1 }, r[1], if full { r[9] } else { r[1] + 1 }, r[2], r[3], r[4], r[5]];
        for (i, n) in c.into_iter().enumerate() {
            let slot = i ^ inv;
            b.chr(slot as u16 * 0x400, 1, n);
            if self.id == 158 && slot < 4 {
                b.nt_vram(slot, (n >> 7 & 1) as u32);
            }
        }
    }
    fn clock(&mut self, delay: u8) {
        if self.reload {
            self.count = self.latch.saturating_add(if self.latch <= 1 { 1 } else { 2 });
            self.reload = false;
        } else if self.count == 0 {
            self.count = self.latch.saturating_add(1);
        }
        self.count -= 1;
        if self.count == 0 && self.on {
            self.delay = delay;
        }
    }
}
impl Mapper for Rambo1 {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.hooks.ppu_bus = true;
        b.prg(0xE000, 8, -1);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr < 0x8000 {
            return;
        }
        match addr & 0xE001 {
            0x8000 => self.sel = v,
            0x8001 => {
                self.r[(self.sel & 15) as usize] = v;
                self.update(b);
            }
            0xA000 if self.id == 64 => b.mirror_vh(v & 1 != 0),
            0xC000 => self.latch = v,
            0xC001 => {
                self.force = self.cycles && v & 1 == 0;
                self.cycles = v & 1 != 0;
                if self.cycles {
                    self.prescale = 0;
                }
                self.reload = true;
            }
            0xE000 => {
                self.on = false;
                b.irq = false;
            }
            0xE001 => self.on = true,
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.delay > 0 {
            self.delay -= 1;
            b.irq |= self.delay == 0;
        }
        if self.cycles || self.force {
            self.prescale = (self.prescale + 1) & 3;
            if self.prescale == 0 {
                self.clock(1);
                self.force = false;
            }
        }
    }
    fn ppu_bus(&mut self, b: &mut Board, addr: u16) {
        if !self.cycles && self.a12.rise(addr, b, 10) {
            self.clock(2);
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.sel, self.r, self.latch, self.count, self.reload, self.on, self.cycles, self.force,
            self.prescale, self.delay);
        self.a12.persist(s);
    }
}

// --- Compteurs simples : 40, 42, 50, 112, 163 ---

pub struct Counter {
    id: u16,
    count: u16,
    on: bool,
    r: [u8; 10],
    toggle: bool,
    /// Suivi de ligne pour le mapper 163.
    line: u16,
}
impl Counter {
    pub fn new(id: u16) -> Self {
        Counter { id, count: 0, on: false, r: [0; 10], toggle: true, line: 0 }
    }
}
impl Mapper for Counter {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = matches!(self.id, 40 | 42 | 50);
        match self.id {
            40 => {
                b.prg(0x6000, 8, 6);
                [4, 5, 0, 7].into_iter().enumerate().for_each(|(i, n)| b.prg(0x8000 + i as u16 * 0x2000, 8, n));
            }
            42 => {
                b.prg(0x6000, 8, 0);
                b.prg(0x8000, 32, -1);
            }
            50 => {
                b.prg(0x6000, 8, 15);
                [8, 9, 0, 11].into_iter().enumerate().for_each(|(i, n)| b.prg(0x8000 + i as u16 * 0x2000, 8, n));
            }
            112 => {
                b.mirror_vh(false);
                b.prg(0xC000, 16, -1);
            }
            163 => {
                b.hooks.cpu_read = true;
                b.hooks.ppu_bus = true;
                b.prg(0x8000, 32, 0);
            }
            _ => {}
        }
    }
    fn read(&mut self, _b: &mut Board, addr: u16) -> Option<u8> {
        if !(0x5000..0x6000).contains(&addr) {
            return None;
        }
        let r = &self.r;
        Some(match addr & 0x7700 {
            0x5100 => r[3] | r[1] | r[0] | !r[2],
            0x5500 if self.toggle => r[3] | r[0],
            0x5500 => 0,
            _ => 4,
        })
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        let n = v as i32;
        match (self.id, addr) {
            (40, 0x8000..=0x9FFF) => {
                self.count = 0;
                b.irq = false;
            }
            (40, 0xA000..=0xBFFF) => self.count = 4096,
            (40, 0xE000..) => b.prg(0xC000, 8, n),
            (42, 0x8000..) => match addr & 0xE003 {
                0x8000 if b.has_chr_rom() => b.chr(0, 8, n & 15),
                0xE000 => b.prg(0x6000, 8, n & 15),
                0xE001 => b.mirror_vh(v & 8 != 0),
                0xE002 => {
                    self.on = v & 2 != 0;
                    if !self.on {
                        self.count = 0;
                        b.irq = false;
                    }
                }
                _ => {}
            },
            (50, 0x4020..=0x5FFF) => match addr & 0x4120 {
                0x4020 => b.prg(0xC000, 8, n & 8 | (n & 1) << 2 | (n & 6) >> 1),
                0x4120 => {
                    self.on = v & 1 != 0;
                    if !self.on {
                        self.count = 0;
                        b.irq = false;
                    }
                }
                _ => {}
            },
            (112, 0x8000..) => {
                match addr & 0xE001 {
                    0x8000 => self.r[8] = v & 7,
                    0xA000 => self.r[(self.r[8] & 7) as usize] = v,
                    0xC000 => self.r[9] = v,
                    0xE000 => b.mirror_vh(v & 1 != 0),
                    _ => return,
                }
                let r = self.r.map(|v| v as i32);
                b.prg(0x8000, 8, r[0]);
                b.prg(0xA000, 8, r[1]);
                b.chr(0, 2, r[2] >> 1);
                b.chr(0x800, 2, r[3] >> 1);
                (0..4).for_each(|i| b.chr(0x1000 + i * 0x400, 1, r[4 + i as usize] | (r[9] >> (4 + i) & 1) << 8));
            }
            (163, 0x5101) => {
                self.toggle ^= self.r[4] != 0 && v == 0;
                self.r[4] = v;
            }
            (163, 0x5000..=0x5FFF) => {
                match addr & 0x7300 {
                    0x5000 => self.r[0] = v,
                    0x5100 => {
                        self.r[1] = v;
                        if v == 6 {
                            b.prg(0x8000, 32, 3);
                        }
                        return;
                    }
                    0x5200 => self.r[2] = v,
                    _ => {
                        self.r[3] = v;
                        return;
                    }
                }
                b.prg(0x8000, 32, (self.r[2] as i32 & 15) << 4 | self.r[0] as i32 & 15);
                if self.r[0] & 0x80 == 0 {
                    b.chr(0, 8, 0);
                }
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        match self.id {
            40 if self.count > 0 => {
                self.count -= 1;
                b.irq |= self.count == 0;
            }
            42 if self.on => {
                self.count = (self.count + 1) & 0x7FFF;
                b.irq = self.count >= 0x6000;
            }
            50 if self.on => {
                self.count += 1;
                if self.count == 0x1000 {
                    self.on = false;
                    b.irq = true;
                }
            }
            _ => {}
        }
    }
    /// Mapper 163 : la moitié haute et la moitié basse de l'écran ont chacune
    /// leur banque ; on la choisit d'après la table de noms lue.
    fn ppu_bus(&mut self, b: &mut Board, addr: u16) {
        if self.r[0] & 0x80 != 0 && addr & 0x3000 == 0x2000 && addr & 0x3FF < 0x3C0 {
            let half = (addr & 0x3FF) >= 0x200;
            if half as u16 != self.line {
                self.line = half as u16;
                b.chr(0, 4, half as i32);
                b.chr(0x1000, 4, half as i32);
            }
        }
    }
    fn state(&mut self, s: &mut State) {
        persist!(s; self.count, self.on, self.r, self.toggle, self.line);
    }
}
