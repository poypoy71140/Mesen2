//! Famicom Disk System : lecteur de disquettes, minuterie et son à table d'ondes.

use crate::board::Board;
use crate::cart::Mapper;
use crate::state::State;
use crate::{persist, stateful};

pub const SIDE_SIZE: usize = 65500;

/// Ajoute les blancs et les codes de contrôle qu'un vrai disque a entre ses blocs.
fn to_flux(side: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 28300 / 8];
    let mut i = 0;
    while i < side.len() {
        let len = match side[i] {
            1 => 56,
            2 => 2,
            3 => 16,
            4 if i >= 3 => 1 + (side[i - 3] as usize | (side[i - 2] as usize) << 8),
            _ => {
                out.push(0x80);
                out.extend_from_slice(&side[i..]);
                break;
            }
        };
        if i + len >= side.len() {
            break;
        }
        out.push(0x80);
        out.extend_from_slice(&side[i..i + len]);
        out.extend_from_slice(&[0x4D, 0x62]);
        out.resize(out.len() + 976 / 8, 0);
        i += len;
    }
    if out.len() < SIDE_SIZE {
        out.resize(SIDE_SIZE, 0);
    }
    out
}

/// Opération inverse, pour enregistrer le disque modifié par le jeu.
fn from_flux(flux: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(SIDE_SIZE);
    let mut i = 0;
    let mut file = 0;
    while i < flux.len() {
        if flux[i] != 0x80 {
            i += 1;
            continue;
        }
        i += 1;
        let len = match flux.get(i) {
            Some(1) => 56,
            Some(2) => 2,
            Some(3) if i + 15 <= flux.len() => {
                file = flux[i + 13] as usize | (flux[i + 14] as usize) << 8;
                16
            }
            Some(4) => 1 + file,
            _ => {
                out.extend_from_slice(&flux[i.min(flux.len())..]);
                break;
            }
        };
        if i + len >= flux.len() {
            break;
        }
        out.extend_from_slice(&flux[i..i + len]);
        i += len + 2;
    }
    out.resize(SIDE_SIZE, 0);
    out
}

stateful! {
    #[derive(Default)]
    struct Envelope { speed: u8, gain: u8, off: bool, up: bool, freq: u16, timer: u32, master: u8 }
}
impl Envelope {
    fn restart(&mut self) {
        self.timer = 8 * (self.speed as u32 + 1) * self.master as u32;
    }
    fn write(&mut self, v: u8) {
        self.speed = v & 0x3F;
        self.up = v & 0x40 != 0;
        self.off = v & 0x80 != 0;
        self.restart();
        if self.off {
            self.gain = self.speed;
        }
    }
    fn tick(&mut self) -> bool {
        if self.off || self.master == 0 {
            return false;
        }
        self.timer = self.timer.saturating_sub(1);
        if self.timer > 0 {
            return false;
        }
        self.restart();
        if self.up && self.gain < 32 {
            self.gain += 1;
        } else if !self.up && self.gain > 0 {
            self.gain -= 1;
        }
        true
    }
}

pub struct Sound {
    wave: [u8; 64],
    table: [u8; 64],
    vol: Envelope,
    modu: Envelope,
    count: i8,
    mod_off: bool,
    mod_pos: u8,
    mod_acc: u16,
    bend: i32,
    pos: u8,
    acc: u16,
    halt: bool,
    env_off: bool,
    write_on: bool,
    master: u8,
    out: f32,
}
impl Sound {
    fn new() -> Self {
        let e = || Envelope { master: 0xE8, ..Default::default() };
        Sound {
            wave: [0; 64],
            table: [0; 64],
            vol: e(),
            modu: e(),
            count: 0,
            mod_off: false,
            mod_pos: 0,
            mod_acc: 0,
            bend: 0,
            pos: 0,
            acc: 0,
            halt: false,
            env_off: false,
            write_on: false,
            master: 0,
            out: 0.0,
        }
    }
    /// Calcul de la modulation, arrondis étranges du circuit compris.
    fn update_bend(&mut self) {
        let mut t = self.count as i32 * self.modu.gain as i32;
        let rest = t & 15;
        t >>= 4;
        if rest > 0 && t & 0x80 == 0 {
            t += if self.count < 0 { -1 } else { 2 };
        }
        if t >= 192 {
            t -= 256;
        } else if t < -64 {
            t += 256;
        }
        t *= self.vol.freq as i32;
        let rest = t & 0x3F;
        self.bend = (t >> 6) + (rest >= 32) as i32;
    }
    fn clock(&mut self) {
        if !self.halt && !self.env_off {
            self.vol.tick();
            if self.modu.tick() {
                self.update_bend();
            }
        }
        if !self.mod_off && self.modu.freq > 0 {
            let (acc, over) = self.mod_acc.overflowing_add(self.modu.freq);
            self.mod_acc = acc;
            if over {
                let step = [0, 1, 2, 4, 0, -4, -2, -1][self.table[self.mod_pos as usize] as usize];
                let n = if self.table[self.mod_pos as usize] == 4 { 0 } else { self.count as i32 + step };
                self.count = ((n + 64).rem_euclid(128) - 64) as i8;
                self.mod_pos = (self.mod_pos + 1) & 63;
                self.update_bend();
            }
        }
        if !self.write_on {
            let level = [36, 24, 17, 14][self.master as usize] * (self.vol.gain as u32).min(32);
            self.out = (self.wave[self.pos as usize] as u32 * level) as f32 / 1152.0 * 0.004;
        }
        let f = self.vol.freq as i32 + self.bend;
        if !self.halt && f > 0 {
            let (acc, over) = self.acc.overflowing_add(f as u16);
            self.acc = acc;
            if over {
                self.pos = (self.pos + 1) & 63;
            }
        }
    }
    fn write(&mut self, addr: u16, v: u8) {
        let low = |f: u16| f & 0xF00 | v as u16;
        let high = |f: u16| f & 0xFF | (v as u16 & 15) << 8;
        match addr {
            0x4040..=0x407F if self.write_on => self.wave[(addr & 63) as usize] = v & 63,
            0x4080 => self.vol.write(v),
            0x4082 => self.vol.freq = low(self.vol.freq),
            0x4083 => {
                self.vol.freq = high(self.vol.freq);
                self.env_off = v & 0x40 != 0;
                self.halt = v & 0x80 != 0;
                if self.halt {
                    self.pos = 0;
                }
                if self.env_off {
                    self.vol.restart();
                    self.modu.restart();
                }
            }
            0x4084 => self.modu.write(v),
            0x4085 => self.count = ((v << 1) as i8) >> 1,
            0x4086 => self.modu.freq = low(self.modu.freq),
            0x4087 => {
                self.modu.freq = high(self.modu.freq);
                self.mod_off = v & 0x80 != 0;
                if self.mod_off {
                    self.mod_acc = 0;
                }
            }
            0x4088 if self.mod_off => {
                for _ in 0..2 {
                    self.table[self.mod_pos as usize] = v & 7;
                    self.mod_pos = (self.mod_pos + 1) & 63;
                }
            }
            0x4089 => {
                self.master = v & 3;
                self.write_on = v & 0x80 != 0;
            }
            0x408A => {
                self.vol.master = v;
                self.modu.master = v;
            }
            _ => {}
        }
        self.update_bend();
    }
    fn read(&self, addr: u16, bus: u8) -> u8 {
        let v = match addr {
            0x4040..=0x407F if self.write_on => self.wave[(addr & 63) as usize],
            0x4040..=0x407F => self.wave[self.pos as usize],
            0x4090 => self.vol.gain,
            0x4092 => self.modu.gain,
            _ => return bus,
        };
        bus & 0xC0 | v
    }
}

pub struct Fds {
    sides: Vec<Vec<u8>>,
    headers: Vec<[u8; 10]>,
    has_header: bool,
    modified: bool,
    side: Option<usize>,

    irq_latch: u16,
    irq_count: u16,
    irq_on: bool,
    irq_again: bool,
    timer_irq: bool,
    disk_irq: bool,
    disk_regs: bool,
    sound_regs: bool,
    ctrl: u8,
    ext: u8,
    out_byte: u8,
    in_byte: u8,
    done: bool,
    pos: usize,
    delay: u32,
    end: bool,
    scanning: bool,
    gap_over: bool,
    crc: u16,
    was_crc: bool,

    // Changement de face automatique
    frame: u32,
    wait_eject: i32,
    wait_insert: i32,
    last_poll: u32,
    polls: u32,

    pub sound: Sound,
}

impl Fds {
    pub fn new(image: &[u8]) -> Option<Self> {
        let has_header = image.starts_with(b"FDS\x1a");
        let raw = if has_header { &image[16..] } else { image };
        let mut sides = Vec::new();
        let mut headers = Vec::new();
        for chunk in raw.chunks(SIDE_SIZE) {
            if chunk.len() < 56 || chunk[0] != 1 {
                continue; // face vide ou données ajoutées en fin de fichier
            }
            headers.push(chunk[15..25].try_into().unwrap());
            sides.push(to_flux(chunk));
        }
        if sides.is_empty() {
            return None;
        }
        Some(Fds {
            sides,
            headers,
            has_header,
            modified: false,
            side: Some(0),
            irq_latch: 0,
            irq_count: 0,
            irq_on: false,
            irq_again: false,
            timer_irq: false,
            disk_irq: false,
            disk_regs: true,
            sound_regs: true,
            ctrl: 0,
            ext: 0,
            out_byte: 0,
            in_byte: 0,
            done: false,
            pos: 0,
            delay: 0,
            end: true,
            scanning: false,
            gap_over: false,
            crc: 0,
            was_crc: false,
            frame: 0,
            wait_eject: -1,
            wait_insert: -1,
            last_poll: 0,
            polls: 0,
            sound: Sound::new(),
        })
    }
    fn update_crc(&mut self, v: u8) {
        self.crc ^= v as u16;
        for _ in 0..8 {
            self.crc = self.crc >> 1 ^ if self.crc & 1 != 0 { 0x8408 } else { 0 };
        }
    }
    fn motor(&self) -> bool {
        self.ctrl & 1 != 0
    }

    fn clock_disk(&mut self) {
        let Some(side) = self.side.filter(|_| self.motor()) else {
            self.end = true;
            self.scanning = false;
            return;
        };
        if self.ctrl & 2 != 0 && !self.scanning {
            return;
        }
        if self.end {
            self.delay = 50_000;
            self.end = false;
            self.pos = 0;
            self.gap_over = false;
            return;
        }
        if self.delay > 0 {
            self.delay -= 1;
            return;
        }
        self.scanning = true;
        self.wait_eject = -1;
        self.wait_insert = -1;
        let ready = self.ctrl & 0x40 != 0;
        let crc_on = self.ctrl & 0x10 != 0;
        let mut irq = self.ctrl & 0x80 != 0;
        if self.ctrl & 4 != 0 {
            let v = self.sides[side][self.pos];
            if !self.was_crc {
                self.update_crc(v);
            }
            if !ready {
                self.gap_over = false;
                self.crc = 0;
            } else if v != 0 && !self.gap_over {
                self.gap_over = true;
                irq = false;
            }
            if self.gap_over {
                self.done = true;
                self.in_byte = v;
                self.disk_irq |= irq;
            }
        } else {
            let mut v = 0;
            if !crc_on {
                self.done = true;
                v = self.out_byte;
                self.disk_irq |= irq;
            }
            if !ready {
                v = 0;
                self.crc = 0;
            }
            if !crc_on {
                self.update_crc(v);
            } else {
                v = self.crc as u8;
                self.crc >>= 8;
            }
            if self.sides[side][self.pos] != v {
                self.sides[side][self.pos] = v;
                self.modified = true;
            }
            self.gap_over = false;
        }
        self.was_crc = crc_on;
        self.pos += 1;
        if self.pos >= self.sides[side].len() {
            self.ctrl &= !1;
            self.disk_irq |= self.ctrl & 0x80 != 0;
            self.wait_eject = 77;
        } else {
            self.delay = 149;
        }
    }

    /// Le BIOS compare l'en-tête attendu : on met la bonne face, comme le ferait le joueur.
    fn auto_side(&mut self, want: [u8; 10]) {
        let mut found = (0..self.headers.len())
            .filter(|&i| want.iter().zip(&self.headers[i]).all(|(w, h)| *w == 0xFF || w == h));
        if let (Some(i), None) = (found.next(), found.next()) {
            self.side = Some(i);
        }
        self.wait_insert = -1;
    }
}

impl Mapper for Fds {
    fn init(&mut self, b: &mut Board) {
        b.hooks.cpu_clock = true;
        b.hooks.cpu_read = true;
        b.hooks.audio = true;
        for i in 0..4 {
            b.prg_ram(0x6000 + i as u16 * 0x2000, 8, i, true);
        }
        b.prg(0xE000, 8, 0);
    }
    fn write(&mut self, b: &mut Board, addr: u16, v: u8) {
        if addr >= 0x6000 || !self.disk_regs && (0x4024..=0x4026).contains(&addr) {
            return;
        }
        match addr {
            0x4020 => self.irq_latch = self.irq_latch & 0xFF00 | v as u16,
            0x4021 => self.irq_latch = self.irq_latch & 0xFF | (v as u16) << 8,
            0x4022 => {
                self.irq_again = v & 1 != 0;
                self.irq_on = v & 2 != 0 && self.disk_regs;
                if self.irq_on { self.irq_count = self.irq_latch } else { self.timer_irq = false }
            }
            0x4023 => {
                self.disk_regs = v & 1 != 0;
                self.sound_regs = v & 2 != 0;
                if !self.disk_regs {
                    self.irq_on = false;
                    self.timer_irq = false;
                    self.disk_irq = false;
                }
            }
            0x4024 => {
                self.out_byte = v;
                self.done = false;
                self.disk_irq = false;
            }
            0x4025 => {
                self.ctrl = v;
                self.disk_irq = false;
                b.mirror_vh(v & 8 != 0);
            }
            0x4026 => self.ext = v,
            0x4040..=0x40FF if self.sound_regs => self.sound.write(addr, v),
            _ => {}
        }
        b.irq = self.timer_irq || self.disk_irq;
    }
    fn read(&mut self, b: &mut Board, addr: u16) -> Option<u8> {
        if addr >= 0x6000 {
            return None;
        }
        let bus = b.open_bus;
        let v = match addr {
            0x4030 if self.disk_regs => {
                let r = bus & 0x24
                    | self.timer_irq as u8
                    | (self.done as u8) << 1
                    | ((b.mirror == crate::board::Mirror::Horizontal) as u8) << 3;
                self.done = false;
                self.timer_irq = false;
                self.disk_irq = false;
                r
            }
            0x4031 if self.disk_regs => {
                self.done = false;
                self.disk_irq = false;
                self.in_byte
            }
            0x4032 if self.disk_regs => {
                let out = self.side.is_none();
                let r = bus & 0xF8 | out as u8 | ((out || !self.scanning) as u8) << 1 | (out as u8) << 2;
                // Un jeu qui interroge sans arrêt le lecteur attend un changement de face.
                self.polls = if self.frame - self.last_poll < 100 { self.polls + 1 } else { 0 };
                self.last_poll = self.frame;
                if self.polls > 20 && self.wait_eject == 0 && self.wait_insert == -1 && self.sides.len() > 1 {
                    self.polls = 0;
                    self.wait_insert = 77;
                    self.side = None;
                }
                r
            }
            // Bit 7 : pile du lecteur en bon état.
            0x4033 if self.disk_regs => self.ext | 0x80,
            0x4040..=0x40FF if self.sound_regs => self.sound.read(addr, bus),
            _ => return None,
        };
        b.irq = self.timer_irq || self.disk_irq;
        Some(v)
    }
    fn cpu_clock(&mut self, b: &mut Board) {
        if self.irq_on {
            if self.irq_count == 0 {
                self.timer_irq = true;
                self.irq_count = self.irq_latch;
                self.irq_on = self.irq_again;
            } else {
                self.irq_count -= 1;
            }
        }
        self.sound.clock();
        self.clock_disk();
        b.irq = self.timer_irq || self.disk_irq;
    }
    fn audio(&mut self) -> f32 {
        self.sound.out
    }
    fn end_frame(&mut self) {
        self.frame += 1;
        if self.wait_eject > 0 {
            self.wait_eject -= 1;
        } else if self.wait_insert > 0 {
            self.wait_insert -= 1;
            if self.wait_insert == 0 {
                self.side = Some(0);
                self.wait_insert = -1;
                self.wait_eject = 200; // nouvel essai si le jeu n'a rien lu d'ici là
            }
        }
    }
    fn disk_header_check(&mut self, want: [u8; 10]) {
        self.auto_side(want);
    }
    fn disk_sides(&self) -> usize {
        self.sides.len()
    }
    fn disk_side(&self) -> Option<usize> {
        self.side
    }
    fn set_disk_side(&mut self, side: Option<usize>) {
        self.side = side.filter(|&s| s < self.sides.len());
    }
    fn save_data(&self) -> Option<Vec<u8>> {
        // Rien à écrire tant que le jeu n'a pas touché au disque.
        if !self.modified {
            return Some(Vec::new());
        }
        let mut out = Vec::new();
        if self.has_header {
            out.extend_from_slice(b"FDS\x1a");
            out.push(self.sides.len() as u8);
            out.resize(16, 0);
        }
        for s in &self.sides {
            out.extend(from_flux(s));
        }
        Some(out)
    }
    fn reset(&mut self, _b: &mut Board) {
        self.side = Some(0);
        self.wait_eject = -1;
        self.wait_insert = -1;
    }
    fn state(&mut self, s: &mut State) {
        let mut side = self.side.map_or(255u8, |v| v as u8);
        persist!(s; self.sides, side, self.modified, self.irq_latch, self.irq_count, self.irq_on, self.irq_again,
            self.timer_irq, self.disk_irq, self.disk_regs, self.sound_regs, self.ctrl, self.ext, self.out_byte,
            self.in_byte, self.done, self.pos, self.delay, self.end, self.scanning, self.gap_over, self.crc,
            self.was_crc, self.frame, self.wait_eject, self.wait_insert, self.last_poll, self.polls);
        self.side = Some(side as usize).filter(|&n| n < self.sides.len());
        if !s.is_saving() {
            self.pos = self.pos.min(SIDE_SIZE - 1);
            self.last_poll = self.last_poll.min(self.frame);
        }
        let a = &mut self.sound;
        persist!(s; a.wave, a.table, a.vol, a.modu, a.count, a.mod_off, a.mod_pos, a.mod_acc, a.bend, a.pos, a.acc,
            a.halt, a.env_off, a.write_on, a.master);
        a.pos &= 63;
        a.mod_pos &= 63;
        a.master &= 3;
        a.table.iter_mut().for_each(|t| *t &= 7);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disque_aller_retour() {
        let mut side = vec![0u8; SIDE_SIZE];
        side[0] = 1;
        side[56] = 2;
        side[57] = 1;
        side[58] = 3;
        side[58 + 13] = 100;
        side[74] = 4;
        for i in 0..100 {
            side[75 + i] = i as u8 ^ 0x80;
        }
        assert_eq!(from_flux(&to_flux(&side)), side);
    }
}
