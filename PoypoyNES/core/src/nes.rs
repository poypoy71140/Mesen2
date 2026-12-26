//! La console complète.

use crate::apu::Apu;
use crate::cart::Cart;
use crate::cpu::Cpu;
use crate::persist;
use crate::ppu::{Ppu, HEIGHT, WIDTH};
use crate::region::Region;
use crate::rom::{Expansion, Game};
use crate::state::State;

pub const BTN_A: u8 = 0x01;
pub const BTN_B: u8 = 0x02;
pub const BTN_SELECT: u8 = 0x04;
pub const BTN_START: u8 = 0x08;
pub const BTN_UP: u8 = 0x10;
pub const BTN_DOWN: u8 = 0x20;
pub const BTN_LEFT: u8 = 0x40;
pub const BTN_RIGHT: u8 = 0x80;

/// Routine du BIOS du lecteur de disquettes qui compare l'en-tête du disque.
const BIOS_CHECK_HEADER: u16 = 0xE445;

const STATE_MAGIC: &[u8; 8] = b"POYNES01";

/// Pistolet : position visée sur l'image et gâchette.
#[derive(Clone, Copy, Default)]
pub struct Gun {
    pub pos: Option<(u16, u16)>,
    pub trigger: bool,
}

pub struct Nes {
    pub cpu: Cpu,
    pub ppu: Ppu,
    pub apu: Apu,
    pub cart: Cart,
    pub region: Region,
    pub(crate) timing_start: u64,
    pub(crate) timing_end: u64,
    /// Horloge à partir de laquelle l'image doit rattraper le processeur.
    ppu_due: u64,
    /// Dernier cycle traité par le son, et cycle où il doit l'être de nouveau.
    apu_at: u64,
    apu_due: u64,
    ram: Box<[u8; 0x800]>,
    bus: u8,
    pub pads: [u8; 4],
    pub gun: Gun,
    /// Accessoire demandé par le jeu ; le joueur peut imposer un multitap.
    pub expansion: Expansion,
    strobe: bool,
    shift: [u32; 2],
    /// Manettes 3 et 4 sur la prise d'extension de la Famicom.
    shift_ext: [u32; 2],
    /// Compte les images où le jeu n'a pas lu la manette : ses propres ralentissements.
    pub pad_polled: bool,
    pub lag_frames: u64,
    game_id: u32,
}

impl Nes {
    pub fn new(game: Game, region: Region, sample_rate: f64) -> Self {
        let Game { board, mapper, expansion, crc, save, .. } = game;
        let mut cart = Cart { board, mapper };
        cart.mapper.init(&mut cart.board);
        if let Some(save) = save {
            let w = cart.board.wram_bytes_mut();
            let n = w.len().min(save.len());
            w[..n].copy_from_slice(&save[..n]);
        }
        let mut n = Nes {
            cpu: Cpu::default(),
            ppu: Ppu::new(region),
            apu: Apu::new(region, sample_rate),
            cart,
            region,
            timing_start: 6,
            timing_end: 6,
            ppu_due: 0,
            apu_at: 0,
            apu_due: 0,
            ram: Box::new([0; 0x800]),
            bus: 0,
            pads: [0; 4],
            gun: Gun::default(),
            expansion,
            strobe: false,
            shift: [0; 2],
            shift_ext: [0; 2],
            pad_polled: false,
            lag_frames: 0,
            game_id: crc,
        };
        n.set_region(region);
        n.cpu_reset(true);
        n
    }

    pub fn set_region(&mut self, r: Region) {
        self.apu_sync();
        self.resync();
        self.region = r;
        let d = r.timing().cpu_div;
        self.timing_start = d / 2;
        self.timing_end = d - d / 2;
        self.cart.board.cpu_div = d;
        self.ppu.set_region(r);
        self.apu.set_region(r);
    }

    // --- Rattrapage ---
    //
    // L'image et le son ne sont simulés que lorsque le processeur peut voir la
    // différence : à un accès aux registres, à un changement de banque ou à une
    // interruption. Le reste du temps, ils avancent par blocs, bien plus vite.

    /// Oblige à recalculer les échéances au prochain cycle.
    fn resync(&mut self) {
        self.ppu_due = 0;
        self.apu_due = 0;
    }
    #[inline(always)]
    pub(crate) fn ppu_tick(&mut self) {
        if self.cpu.master > self.ppu_due {
            self.ppu_sync();
        }
    }
    #[inline(never)]
    fn ppu_sync(&mut self) {
        self.ppu.run(self.cpu.master.saturating_sub(1), &mut self.cart);
        self.ppu_due = self.ppu.next_due(&self.cart);
    }
    #[inline(always)]
    pub(crate) fn apu_tick(&mut self) {
        if self.cart.board.hooks.audio {
            let exp = self.cart.mapper.audio();
            self.apu.clock(self.cpu.cycles, exp);
            self.apu_at = self.cpu.cycles;
        } else if self.cpu.cycles >= self.apu_due {
            self.apu_sync();
        }
    }
    #[inline(never)]
    pub(crate) fn apu_sync(&mut self) {
        self.apu.run(self.apu_at, self.cpu.cycles);
        self.apu_at = self.cpu.cycles;
        self.apu_due = self.cpu.cycles + self.apu.next_due();
    }

    pub fn reset(&mut self) {
        self.apu_sync();
        self.ppu_sync();
        self.resync();
        let Cart { board, mapper } = &mut self.cart;
        mapper.reset(board);
        self.ppu.reset();
        self.apu.reset();
        self.cpu_reset(false);
    }

    /// Simule jusqu'à la fin de l'image en cours.
    pub fn run_frame(&mut self) {
        self.ppu.frame_ready = false;
        self.pad_polled = false;
        let disk = self.cart.mapper.disk_sides() > 0;
        while !self.ppu.frame_ready {
            if disk && self.cpu.pc == BIOS_CHECK_HEADER {
                self.check_disk_header();
            }
            self.step();
        }
        if !self.pad_polled {
            self.lag_frames += 1;
        }
        self.apu_sync();
        self.cart.mapper.end_frame();
    }

    fn check_disk_header(&mut self) {
        let at = u16::from_le_bytes([self.ram[0], self.ram[1]]);
        let want = std::array::from_fn(|i| match at.wrapping_add(i as u16) {
            a @ 0..=0x1FFF => self.ram[(a & 0x7FF) as usize],
            a @ 0x6000.. => self.cart.board.read_prg(a),
            _ => 0xFF,
        });
        self.cart.mapper.disk_header_check(want);
    }

    pub fn frame(&self) -> &[u16; WIDTH * HEIGHT] {
        &self.ppu.frame
    }

    /// Données à écrire sur le disque du PC, si le jeu en a.
    pub fn save_data(&self) -> Option<Vec<u8>> {
        let Cart { board, mapper } = &self.cart;
        if let Some(own) = mapper.save_data() {
            return Some(own).filter(|d| !d.is_empty() && (board.battery || mapper.disk_sides() > 0));
        }
        board.battery.then(|| [board.wram_bytes(), mapper.extra_save()].concat())
    }

    // --- Bus processeur ---

    #[inline(always)]
    pub(crate) fn bus_read(&mut self, addr: u16) -> u8 {
        let v = match addr {
            0..=0x1FFF => self.ram[(addr & 0x7FF) as usize],
            0x2000..=0x3FFF => {
                self.ppu_sync();
                self.ppu_due = 0;
                self.ppu.read(addr, &mut self.cart)
            }
            0x4000..=0x401F => match addr {
                // $4015 est interne à la puce : il ne laisse pas de trace sur le bus.
                0x4015 => {
                    self.apu_sync();
                    self.apu_due = 0;
                    return self.apu.read_status() | (self.bus & 0x20);
                }
                0x4016 | 0x4017 => self.read_pad((addr & 1) as usize),
                _ => self.bus,
            },
            _ => {
                self.cart.board.open_bus = self.bus;
                if self.cart.board.hooks.cpu_read {
                    self.ppu_sync();
                    self.ppu_due = 0;
                }
                self.cart.cpu_read(addr)
            }
        };
        self.bus = v;
        v
    }

    #[inline(always)]
    pub(crate) fn bus_write(&mut self, addr: u16, v: u8) {
        self.bus = v;
        match addr {
            0..=0x1FFF => self.ram[(addr & 0x7FF) as usize] = v,
            0x2000..=0x3FFF => {
                self.ppu_sync();
                self.ppu_due = 0;
                self.cart.mapper.spy_ppu_write(&mut self.cart.board, addr & 7, v);
                self.ppu.write(addr, v, &mut self.cart);
            }
            0x4000..=0x401F => match addr {
                0x4014 => {
                    self.cpu.oam_dma = Some(v);
                    self.cpu.need_halt = true;
                }
                0x4016 => {
                    self.strobe = v & 1 != 0;
                    if self.strobe {
                        self.latch_pads();
                    }
                }
                _ => {
                    self.apu_sync();
                    self.apu_due = 0;
                    let odd = self.cpu.cycles & 1 != 0;
                    self.apu.write(addr, v, odd);
                }
            },
            _ => {
                self.ppu_sync();
                self.ppu_due = 0;
                self.cart.board.open_bus = v;
                self.cart.cpu_write(addr, v)
            }
        }
    }

    // --- Manettes ---

    fn latch_pads(&mut self) {
        for i in 0..2 {
            self.shift[i] = if self.expansion == Expansion::FourScore {
                let sig = if i == 0 { 0x10 } else { 0x20 };
                self.pads[i] as u32 | (self.pads[i + 2] as u32) << 8 | sig << 16 | 0xFF00_0000
            } else {
                self.pads[i] as u32 | 0xFFFF_FF00
            };
            self.shift_ext[i] = self.pads[i + 2] as u32 | 0xFFFF_FF00;
        }
    }
    fn read_pad(&mut self, port: usize) -> u8 {
        self.pad_polled = true;
        let mut r = self.bus & 0xE0;
        if port == 1 && self.expansion == Expansion::Zapper {
            self.ppu_sync();
            if !self.gun_sees_light() {
                r |= 0x08;
            }
            if self.gun.trigger {
                r |= 0x10;
            }
            return r;
        }
        if self.strobe {
            self.latch_pads();
        }
        r |= (self.shift[port] & 1) as u8;
        self.shift[port] = self.shift[port] >> 1 | 0x8000_0000;
        if self.expansion == Expansion::FamicomFour {
            r |= (self.shift_ext[port] as u8 & 1) << 1;
            self.shift_ext[port] = self.shift_ext[port] >> 1 | 0x8000_0000;
        }
        r
    }
    fn gun_sees_light(&self) -> bool {
        let Some((x, y)) = self.gun.pos else { return false };
        let (line, dot) = (self.ppu.line, self.ppu.dot);
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let (px, py) = (x as i32 + dx, y as i32 + dy);
                if !(0..256).contains(&px) || !(0..240).contains(&py) {
                    continue;
                }
                // L'écran cathodique ne reste lumineux que quelques lignes.
                let lit = line >= py && line - py <= 20 && (line != py || dot > px);
                let c = self.ppu.frame[py as usize * WIDTH + px as usize] & 0x3F;
                if lit && (c & 0x30 >= 0x20 && c & 0x0F < 0x0E || c == 0x10) {
                    return true;
                }
            }
        }
        false
    }

    // --- Sauvegarde instantanée ---

    fn persist(&mut self, s: &mut State) {
        // Les manettes de la prise d'extension ne sont pas gardées : elles sont relues à chaque image.
        s.bytes(&mut self.ram[..]);
        persist!(s; self.apu_at, self.bus, self.strobe, self.shift, self.lag_frames);
        self.cpu.persist(s);
        self.ppu.persist(s);
        self.apu.persist(s);
        self.cart.board.persist(s);
        self.cart.mapper.state(s);
        s.failed |= self.apu_at > self.cpu.cycles;
        self.resync();
    }

    fn raw_state(&mut self) -> Vec<u8> {
        let mut s = State::saver();
        self.persist(&mut s);
        s.finish()
    }

    pub fn save_state(&mut self) -> Vec<u8> {
        let mut out = STATE_MAGIC.to_vec();
        out.extend_from_slice(&self.game_id.to_le_bytes());
        out.push(self.region as u8);
        out.extend(self.raw_state());
        out
    }

    /// Reprend un état ; en cas d'échec, la partie en cours n'est pas touchée.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        if data.len() < 13 || &data[..8] != STATE_MAGIC {
            return Err("fichier de sauvegarde illisible ou d'une autre version");
        }
        if data[8..12] != self.game_id.to_le_bytes() {
            return Err("cette sauvegarde vient d'un autre jeu");
        }
        let old_region = self.region;
        let backup = self.raw_state();
        self.set_region(match data[12] {
            0 => Region::Ntsc,
            1 => Region::Pal,
            _ => Region::Dendy,
        });
        let mut s = State::loader(data[13..].to_vec());
        self.persist(&mut s);
        if s.failed || !s.at_end() {
            self.set_region(old_region);
            self.persist(&mut State::loader(backup));
            return Err("sauvegarde abîmée");
        }
        Ok(())
    }

    pub fn ram(&self) -> &[u8; 0x800] {
        &self.ram
    }
    /// Change une case de la mémoire interne : outil d'essai.
    pub fn poke_ram(&mut self, addr: u16, v: u8) {
        self.ram[(addr & 0x7FF) as usize] = v;
    }
    pub fn peek_ram(&self, addr: u16) -> u8 {
        self.ram[(addr & 0x7FF) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rom::{self, Extras};

    /// Lit une prise `n` fois, bit par bit, du premier au dernier.
    fn read(n: &mut Nes, port: usize, mask: u8, count: u32) -> u32 {
        (0..count).fold(0, |v, i| v | ((n.read_pad(port) & mask != 0) as u32) << i)
    }

    #[test]
    fn quatre_joueurs() {
        let mut data = vec![0u8; 16 + 0x4000 + 0x2000];
        data[..6].copy_from_slice(b"NES\x1A\x01\x01");
        let extras = Extras { original: None, save: None, disk_bios: None };
        let game = rom::load("essai.nes", &data, extras).unwrap_or_else(|e| panic!("{e}"));
        let mut n = Nes::new(game, Region::Ntsc, 48_000.0);
        n.pads = [0x81, 0x42, 0x24, 0x18];

        // NES Four Score : joueurs 1 puis 3, puis la signature de l'accessoire.
        n.expansion = Expansion::FourScore;
        n.latch_pads();
        assert_eq!(read(&mut n, 0, 1, 24), 0x10_24_81);
        assert_eq!(read(&mut n, 1, 1, 24), 0x20_18_42);

        // Famicom : joueurs 3 et 4 sur le deuxième fil, en même temps que 1 et 2.
        n.expansion = Expansion::FamicomFour;
        n.latch_pads();
        let both: Vec<u8> = (0..8).map(|_| n.read_pad(0)).collect();
        let wire = |bit: u8| both.iter().enumerate().fold(0u8, |v, (i, b)| v | (b >> bit & 1) << i);
        assert_eq!((wire(0), wire(1)), (0x81, 0x24));
        assert_eq!(read(&mut n, 1, 2, 8), 0x18);
    }
}
