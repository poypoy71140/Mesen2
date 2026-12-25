//! Mémoire de la cartouche : toutes les puces sont dans un seul bloc et les
//! banques visibles sont de simples décalages dedans.

use crate::persist;
use crate::state::State;

const WRITABLE: u32 = 0x8000_0000;
const UNMAPPED: u32 = 0x4000_0000;
const OFFSET: u32 = 0x3FFF_FFFF;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mirror {
    Horizontal,
    Vertical,
    ScreenA,
    ScreenB,
    FourScreen,
}

/// Ce que le mapper demande à recevoir ; évite les appels inutiles.
#[derive(Clone, Copy, Default)]
pub struct Hooks {
    pub cpu_clock: bool,
    pub cpu_read: bool,
    pub ppu_bus: bool,
    pub ppu_read: bool,
    pub audio: bool,
}

pub struct Board {
    mem: Vec<u8>,
    prg_len: usize,
    chr_rom_base: usize,
    chr_rom_len: usize,
    chr_ram_base: usize,
    chr_ram_len: usize,
    wram_base: usize,
    wram_len: usize,
    vram_base: usize,
    prg: [u32; 10], // pages de 4 Ko depuis $6000
    chr: [u32; 8],  // pages de 1 Ko
    nt: [u32; 4],
    pub irq: bool,
    pub hooks: Hooks,
    pub battery: bool,
    pub bus_conflicts: bool,
    pub header_mirror: Mirror,
    pub mirror: Mirror,
    pub submapper: u8,
    pub open_bus: u8,
    pub cpu_cycle: u64,
    /// Horloge du processeur d'image au dernier accès (`hooks.ppu_bus`).
    pub bus_clock: u64,
    /// Horloges maîtres par cycle processeur.
    pub cpu_div: u64,
}

pub struct BoardConfig {
    pub prg: Vec<u8>,
    pub chr: Vec<u8>,
    pub chr_ram: usize,
    pub wram: usize,
    pub battery: bool,
    pub mirror: Mirror,
    pub submapper: u8,
    pub bus_conflicts: bool,
}

impl Board {
    pub fn new(c: BoardConfig) -> Self {
        let mut mem = c.prg;
        // Une image tronquée est complétée pour que chaque banque existe.
        let prg_len = mem.len().max(1).div_ceil(0x1000) * 0x1000;
        mem.resize(prg_len, 0xFF);
        let chr_rom_base = mem.len();
        mem.extend_from_slice(&c.chr);
        let chr_rom_len = c.chr.len().div_ceil(0x400) * 0x400;
        mem.resize(chr_rom_base + chr_rom_len, 0);
        let chr_ram_base = mem.len();
        let chr_ram_len = c.chr_ram.div_ceil(0x400) * 0x400;
        mem.resize(chr_ram_base + chr_ram_len, 0);
        let wram_base = mem.len();
        let wram_len = c.wram.div_ceil(0x1000) * 0x1000;
        mem.resize(wram_base + wram_len, 0);
        let vram_base = mem.len();
        mem.resize(vram_base + 0x1000, 0);
        let mut b = Board {
            mem,
            prg_len,
            chr_rom_base,
            chr_rom_len,
            chr_ram_base,
            chr_ram_len,
            wram_base,
            wram_len,
            vram_base,
            prg: [UNMAPPED; 10],
            chr: [UNMAPPED; 8],
            nt: [0; 4],
            irq: false,
            hooks: Hooks::default(),
            battery: c.battery,
            bus_conflicts: c.bus_conflicts,
            header_mirror: c.mirror,
            mirror: c.mirror,
            submapper: c.submapper,
            open_bus: 0,
            cpu_cycle: 0,
            bus_clock: 0,
            cpu_div: 12,
        };
        b.set_mirror(c.mirror);
        b.wram(0);
        b.prg(0x8000, 32, 0);
        b.chr(0x0000, 8, 0);
        b
    }

    /// Cycle processeur pendant lequel tombe l'accès graphique en cours.
    #[inline]
    pub fn bus_cycle(&self) -> u64 {
        self.bus_clock / self.cpu_div
    }
    pub fn prg_len(&self) -> usize {
        self.prg_len
    }
    pub fn has_chr_rom(&self) -> bool {
        self.chr_rom_len > 0
    }
    pub fn chr_rom_len(&self) -> usize {
        self.chr_rom_len
    }
    /// Tous les dessins du jeu, quand ils sont en mémoire morte.
    pub fn chr_rom(&self) -> &[u8] {
        &self.mem[self.chr_rom_base..self.chr_rom_base + self.chr_rom_len]
    }
    /// Dessins copiés en mémoire vive par le jeu.
    pub fn chr_ram_bytes(&self) -> &[u8] {
        &self.mem[self.chr_ram_base..self.chr_ram_base + self.chr_ram_len]
    }
    /// Mémoire vidéo interne de la console (plans de décor).
    pub fn vram_bytes(&self) -> &[u8] {
        &self.mem[self.vram_base..self.vram_base + 0x800]
    }
    pub fn wram_len(&self) -> usize {
        self.wram_len
    }
    pub fn wram_bytes(&self) -> &[u8] {
        &self.mem[self.wram_base..self.wram_base + self.wram_len]
    }
    pub fn wram_bytes_mut(&mut self) -> &mut [u8] {
        &mut self.mem[self.wram_base..self.wram_base + self.wram_len]
    }

    // --- Accès ---

    #[inline(always)]
    pub fn read_prg(&self, addr: u16) -> u8 {
        let p = self.prg[((addr - 0x6000) >> 12) as usize];
        if p & UNMAPPED != 0 {
            return self.open_bus;
        }
        self.mem[(p & OFFSET) as usize + (addr & 0xFFF) as usize]
    }
    #[inline(always)]
    pub fn write_prg(&mut self, addr: u16, v: u8) {
        let p = self.prg[((addr - 0x6000) >> 12) as usize];
        if p & WRITABLE != 0 {
            self.mem[(p & OFFSET) as usize + (addr & 0xFFF) as usize] = v;
        }
    }
    #[inline(always)]
    fn ppu_page(&self, addr: u16) -> u32 {
        if addr & 0x2000 == 0 {
            self.chr[(addr >> 10 & 7) as usize]
        } else {
            self.nt[(addr >> 10 & 3) as usize]
        }
    }
    #[inline(always)]
    pub fn read_ppu(&self, addr: u16) -> u8 {
        let p = self.ppu_page(addr);
        if p & UNMAPPED != 0 {
            return addr as u8;
        }
        self.mem[(p & OFFSET) as usize + (addr & 0x3FF) as usize]
    }
    #[inline(always)]
    pub fn write_ppu(&mut self, addr: u16, v: u8) {
        let p = self.ppu_page(addr);
        if p & WRITABLE != 0 {
            self.mem[(p & OFFSET) as usize + (addr & 0x3FF) as usize] = v;
        }
    }

    // --- Banques de programme ---

    /// Place une banque ROM de `kb` Ko à `addr`. Les numéros négatifs partent de la fin.
    pub fn prg(&mut self, addr: u16, kb: usize, bank: i32) {
        let n = kb / 4;
        let total = (self.prg_len / 0x1000) as i32;
        let first = ((addr - 0x6000) >> 12) as usize;
        for i in 0..n {
            if first + i < 10 {
                let page = (bank * n as i32 + i as i32).rem_euclid(total);
                self.prg[first + i] = page as u32 * 0x1000;
            }
        }
    }
    /// Place une banque de RAM de cartouche.
    pub fn prg_ram(&mut self, addr: u16, kb: usize, bank: i32, writable: bool) {
        let n = kb / 4;
        let total = (self.wram_len / 0x1000) as i32;
        let first = ((addr - 0x6000) >> 12) as usize;
        for i in 0..n {
            self.prg[first + i] = if total == 0 {
                UNMAPPED
            } else {
                let page = (bank * n as i32 + i as i32).rem_euclid(total);
                (self.wram_base as u32 + page as u32 * 0x1000) | if writable { WRITABLE } else { 0 }
            };
        }
    }
    pub fn wram(&mut self, bank: i32) {
        self.prg_ram(0x6000, 8, bank, true);
    }
    pub fn unmap(&mut self, addr: u16, kb: usize) {
        let first = ((addr - 0x6000) >> 12) as usize;
        for i in 0..kb / 4 {
            self.prg[first + i] = UNMAPPED;
        }
    }
    /// RAM $6000 selon les bits d'autorisation habituels.
    pub fn wram_access(&mut self, bank: i32, enabled: bool, writable: bool) {
        if enabled {
            self.prg_ram(0x6000, 8, bank, writable);
        } else {
            self.unmap(0x6000, 8);
        }
    }

    // --- Banques graphiques ---

    fn chr_region(&self, ram: bool) -> (usize, usize, u32) {
        if ram || self.chr_rom_len == 0 {
            (self.chr_ram_base, self.chr_ram_len, WRITABLE)
        } else {
            (self.chr_rom_base, self.chr_rom_len, 0)
        }
    }
    fn chr_page(&self, ram: bool, page: i32) -> u32 {
        let (base, len, flag) = self.chr_region(ram);
        if len == 0 {
            return UNMAPPED;
        }
        (base as u32 + page.rem_euclid((len / 0x400) as i32) as u32 * 0x400) | flag
    }
    pub fn chr(&mut self, addr: u16, kb: usize, bank: i32) {
        self.chr_src(addr, kb, bank, false);
    }
    pub fn chr_ram(&mut self, addr: u16, kb: usize, bank: i32) {
        self.chr_src(addr, kb, bank, true);
    }
    pub fn chr_src(&mut self, addr: u16, kb: usize, bank: i32, ram: bool) {
        let first = (addr >> 10) as usize;
        for i in 0..kb {
            self.chr[first + i] = self.chr_page(ram, bank * kb as i32 + i as i32);
        }
    }
    /// Fait lire la RAM vidéo de la console comme des graphismes (Namco 163).
    pub fn chr_vram(&mut self, slot: usize, page: u32) {
        self.chr[slot] = (self.vram_base as u32 + (page & 3) * 0x400) | WRITABLE;
    }
    pub fn chr_unmap(&mut self) {
        self.chr = [UNMAPPED; 8];
    }
    pub fn chr_protect(&mut self) {
        for p in &mut self.chr {
            *p &= !WRITABLE;
        }
    }
    /// Lit directement un octet CHR (banque de 1 Ko explicite), pour la MMC5.
    pub fn chr_byte(&self, page: i32, off: u16) -> u8 {
        let p = self.chr_page(false, page);
        if p & UNMAPPED != 0 {
            return 0;
        }
        self.mem[(p & OFFSET) as usize + (off & 0x3FF) as usize]
    }

    // --- Tables de noms ---

    pub fn set_mirror(&mut self, m: Mirror) {
        self.mirror = m;
        let t: [u32; 4] = match m {
            Mirror::Horizontal => [0, 0, 1, 1],
            Mirror::Vertical => [0, 1, 0, 1],
            Mirror::ScreenA => [0; 4],
            Mirror::ScreenB => [1; 4],
            Mirror::FourScreen => [0, 1, 2, 3],
        };
        for i in 0..4 {
            self.nt_vram(i, t[i]);
        }
    }
    pub fn nt_vram(&mut self, slot: usize, page: u32) {
        self.nt[slot] = (self.vram_base as u32 + (page & 3) * 0x400) | WRITABLE;
    }
    pub fn nt_chr(&mut self, slot: usize, page: i32) {
        self.nt[slot] = self.chr_page(false, page);
    }
    /// Miroir commandé par un bit : 0 = vertical, 1 = horizontal.
    pub fn mirror_vh(&mut self, horizontal: bool) {
        self.set_mirror(if horizontal { Mirror::Horizontal } else { Mirror::Vertical });
    }
    pub fn mirror_ab(&mut self, b: bool) {
        self.set_mirror(if b { Mirror::ScreenB } else { Mirror::ScreenA });
    }
    /// Ordre MMC1 inversé fréquent : V, H, A, B.
    pub fn mirror_vhab(&mut self, v: u8) {
        self.set_mirror(match v & 3 {
            0 => Mirror::Vertical,
            1 => Mirror::Horizontal,
            2 => Mirror::ScreenA,
            _ => Mirror::ScreenB,
        });
    }

    pub fn persist(&mut self, s: &mut State) {
        let ram_start = self.chr_ram_base;
        s.bytes(&mut self.mem[ram_start..]);
        persist!(s; self.prg, self.chr, self.nt, self.irq, self.open_bus, self.cpu_cycle);
        let mut m = self.mirror as u8;
        persist!(s; m);
        self.mirror = match m {
            0 => Mirror::Horizontal,
            1 => Mirror::Vertical,
            2 => Mirror::ScreenA,
            3 => Mirror::ScreenB,
            _ => Mirror::FourScreen,
        };
        // Un fichier abîmé ne doit pas pouvoir pointer hors de la mémoire.
        let len = self.mem.len();
        let bad = |p: &u32, size: usize| p & UNMAPPED == 0 && (p & OFFSET) as usize + size > len;
        if self.prg.iter().any(|p| bad(p, 0x1000)) || self.chr.iter().chain(&self.nt).any(|p| bad(p, 0x400)) {
            s.failed = true;
        }
    }
}
