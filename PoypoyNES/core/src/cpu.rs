//! Processeur 6502 (2A03/2A07) simulé accès par accès, instructions non
//! documentées et cycles volés par les transferts DMA compris.

use crate::nes::Nes;
use crate::persist;
use crate::state::State;

const C: u8 = 0x01;
const Z: u8 = 0x02;
const I: u8 = 0x04;
const D: u8 = 0x08;
const B: u8 = 0x10;
const U: u8 = 0x20;
const V: u8 = 0x40;
const N: u8 = 0x80;

#[derive(Default)]
pub struct Cpu {
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
    pub cycles: u64,
    pub master: u64,
    pub jammed: bool,
    prev_nmi_line: bool,
    need_nmi: bool,
    prev_need_nmi: bool,
    run_irq: bool,
    prev_run_irq: bool,
    // Transferts DMA
    pub need_halt: bool,
    pub oam_dma: Option<u8>,
    pub dmc_dma: bool,
    pub dmc_abort: bool,
    pub need_dummy: bool,
}

impl Cpu {
    pub fn persist(&mut self, s: &mut State) {
        let mut dma = self.oam_dma.map_or(-1i32, |v| v as i32);
        persist!(s; self.pc, self.a, self.x, self.y, self.sp, self.p, self.cycles, self.master, self.jammed,
            self.prev_nmi_line, self.need_nmi, self.prev_need_nmi, self.run_irq, self.prev_run_irq,
            self.need_halt, dma, self.dmc_dma, self.dmc_abort, self.need_dummy);
        self.oam_dma = u8::try_from(dma).ok();
    }
}

impl Nes {
    pub(crate) fn cpu_reset(&mut self, power_on: bool) {
        if power_on {
            self.cpu = Cpu { sp: 0xFD, p: I | U, ..Cpu::default() };
        } else {
            self.cpu.sp = self.cpu.sp.wrapping_sub(3);
            self.cpu.p |= I;
            self.cpu.jammed = false;
        }
        self.cpu.need_nmi = false;
        self.cpu.prev_need_nmi = false;
        self.cpu.run_irq = false;
        self.cpu.prev_run_irq = false;
        self.cpu.need_halt = false;
        self.cpu.oam_dma = None;
        self.cpu.dmc_dma = false;
        self.cpu.dmc_abort = false;
        self.cpu.need_dummy = false;
        self.cpu.pc = self.bus_read(0xFFFC) as u16 | (self.bus_read(0xFFFD) as u16) << 8;
        for _ in 0..8 {
            self.start_cycle(true);
            self.end_cycle(true);
        }
    }

    // --- Cycle processeur ---

    #[inline(always)]
    fn start_cycle(&mut self, read: bool) {
        let half = self.timing_start;
        self.cpu.master += if read { half - 1 } else { half + 1 };
        self.cpu.cycles += 1;
        self.cart.board.cpu_cycle = self.cpu.cycles;
        self.ppu_tick();
        if self.cart.board.hooks.cpu_clock {
            self.cart.mapper.cpu_clock(&mut self.cart.board);
        }
        self.apu_tick();
        if self.apu.dmc.event != 0 {
            self.dmc_event();
        }
    }
    #[cold]
    fn dmc_event(&mut self) {
        match std::mem::take(&mut self.apu.dmc.event) {
            1 => {
                self.cpu.dmc_dma = true;
                self.cpu.need_dummy = true;
                self.cpu.need_halt = true;
            }
            _ => {
                if self.cpu.dmc_dma {
                    if self.cpu.need_halt {
                        // Pas encore commencé : simple annulation.
                        self.cpu.dmc_dma = false;
                        self.cpu.need_dummy = false;
                        self.cpu.need_halt = self.cpu.oam_dma.is_some();
                    } else {
                        self.cpu.dmc_abort = true;
                    }
                }
            }
        }
    }
    #[inline(always)]
    fn end_cycle(&mut self, read: bool) {
        let half = self.timing_end;
        self.cpu.master += if read { half + 1 } else { half - 1 };
        self.ppu_tick();
        let c = &mut self.cpu;
        // Les interruptions sont regardées à la fin de l'avant-dernier cycle.
        c.prev_need_nmi = c.need_nmi;
        if self.ppu.nmi && !c.prev_nmi_line {
            c.need_nmi = true;
        }
        c.prev_nmi_line = self.ppu.nmi;
        c.prev_run_irq = c.run_irq;
        c.run_irq = (self.apu.frame_irq || self.apu.dmc.irq || self.cart.board.irq) && c.p & I == 0;
    }

    #[inline(always)]
    pub(crate) fn rd(&mut self, addr: u16) -> u8 {
        if self.cpu.need_halt {
            self.run_dma(addr);
        }
        self.start_cycle(true);
        let v = self.bus_read(addr);
        self.end_cycle(true);
        v
    }
    #[inline(always)]
    pub(crate) fn wr(&mut self, addr: u16, v: u8) {
        self.start_cycle(false);
        self.bus_write(addr, v);
        self.end_cycle(false);
    }

    /// Le processeur est arrêté sur une lecture pendant que les DMA se servent du bus.
    #[cold]
    fn run_dma(&mut self, addr: u16) {
        let joy = addr == 0x4016 || addr == 0x4017;
        let ntsc_like = self.region != crate::region::Region::Pal;
        // Une manette ne voit qu'une impulsion si la lecture volée tombe sur le même registre.
        let skip_first = joy && self.cpu.dmc_dma && self.apu.dmc.addr & 0x1F == addr & 0x1F;
        let skip_dummy = !ntsc_like || joy;

        self.cpu.need_halt = false;
        self.start_cycle(true);
        if ntsc_like && !skip_first && !(self.cpu.dmc_abort && joy) {
            self.bus_read(addr);
        }
        self.end_cycle(true);
        if self.cpu.dmc_abort {
            self.cpu.dmc_dma = false;
            self.cpu.dmc_abort = false;
            if self.cpu.oam_dma.is_none() {
                self.cpu.need_dummy = false;
                return;
            }
        }

        let mut count = 0u16;
        let mut latch = 0u8;
        while self.cpu.dmc_dma || self.cpu.oam_dma.is_some() {
            let get = self.cpu.cycles & 1 == 0;
            let dmc_ready = self.cpu.dmc_dma && !self.cpu.need_halt && !self.cpu.need_dummy;
            if get && dmc_ready {
                self.dma_cycle_start();
                let a = self.apu.dmc.addr;
                let v = self.bus_read(a);
                self.end_cycle(true);
                self.cpu.dmc_dma = false;
                self.cpu.dmc_abort = false;
                self.apu_sync();
                self.apu.dmc.fill(v);
                self.apu_sync();
            } else if let (true, Some(page)) = (get, self.cpu.oam_dma) {
                self.dma_cycle_start();
                latch = self.bus_read((page as u16) << 8 | count >> 1);
                self.end_cycle(true);
                count += 1;
            } else if !get && self.cpu.oam_dma.is_some() && count & 1 != 0 {
                self.dma_cycle_start();
                self.bus_write(0x2004, latch);
                self.end_cycle(true);
                count += 1;
                if count == 0x200 {
                    self.cpu.oam_dma = None;
                }
            } else {
                self.dma_cycle_start();
                if !skip_dummy {
                    self.bus_read(addr);
                }
                self.end_cycle(true);
            }
        }
    }
    fn dma_cycle_start(&mut self) {
        if self.cpu.dmc_abort {
            self.cpu.dmc_dma = false;
            self.cpu.dmc_abort = false;
            self.cpu.need_dummy = false;
            self.cpu.need_halt = false;
        } else if self.cpu.need_halt {
            self.cpu.need_halt = false;
        } else if self.cpu.need_dummy {
            self.cpu.need_dummy = false;
        }
        self.start_cycle(true);
    }

    // --- Aides ---

    #[inline(always)]
    fn imm(&mut self) -> u8 {
        let v = self.rd(self.cpu.pc);
        self.cpu.pc = self.cpu.pc.wrapping_add(1);
        v
    }
    #[inline(always)]
    fn imm16(&mut self) -> u16 {
        let lo = self.imm() as u16;
        lo | (self.imm() as u16) << 8
    }
    #[inline(always)]
    fn idle(&mut self) {
        self.rd(self.cpu.pc);
    }
    #[inline(always)]
    fn push(&mut self, v: u8) {
        self.wr(0x100 | self.cpu.sp as u16, v);
        self.cpu.sp = self.cpu.sp.wrapping_sub(1);
    }
    #[inline(always)]
    fn pop(&mut self) -> u8 {
        self.cpu.sp = self.cpu.sp.wrapping_add(1);
        self.rd(0x100 | self.cpu.sp as u16)
    }
    #[inline(always)]
    fn flag(&mut self, f: u8, on: bool) {
        if on { self.cpu.p |= f } else { self.cpu.p &= !f }
    }
    #[inline(always)]
    fn nz(&mut self, v: u8) {
        self.cpu.p = self.cpu.p & !(N | Z) | (v & N) | if v == 0 { Z } else { 0 };
    }

    // --- Modes d'adressage ---

    #[inline(always)]
    fn zp(&mut self) -> u16 {
        self.imm() as u16
    }
    #[inline(always)]
    fn zpi(&mut self, i: u8) -> u16 {
        let b = self.imm();
        self.rd(b as u16);
        b.wrapping_add(i) as u16
    }
    /// Absolu indexé ; `w` force le cycle de correction (écritures).
    #[inline(always)]
    fn absi(&mut self, i: u8, w: bool) -> u16 {
        let base = self.imm16();
        self.fix_page(base, i, w)
    }
    #[inline(always)]
    fn fix_page(&mut self, base: u16, i: u8, w: bool) -> u16 {
        let a = base.wrapping_add(i as u16);
        if w || (a ^ base) & 0xFF00 != 0 {
            self.rd((base & 0xFF00) | (a & 0xFF));
        }
        a
    }
    #[inline(always)]
    fn izx(&mut self) -> u16 {
        let b = self.imm();
        self.rd(b as u16);
        let b = b.wrapping_add(self.cpu.x);
        self.rd(b as u16) as u16 | (self.rd(b.wrapping_add(1) as u16) as u16) << 8
    }
    #[inline(always)]
    fn izy_base(&mut self) -> u16 {
        let b = self.imm();
        self.rd(b as u16) as u16 | (self.rd(b.wrapping_add(1) as u16) as u16) << 8
    }
    #[inline(always)]
    fn izy(&mut self, w: bool) -> u16 {
        let base = self.izy_base();
        self.fix_page(base, self.cpu.y, w)
    }

    /// Mode selon les bits 2 à 4 du code, colonnes « 01 » et « 11 ».
    #[inline(always)]
    fn addr_alu(&mut self, op: u8, w: bool, idx: u8) -> u16 {
        match op >> 2 & 7 {
            0 => self.izx(),
            1 => self.zp(),
            3 => self.imm16(),
            4 => self.izy(w),
            5 => self.zpi(idx),
            6 => self.absi(self.cpu.y, w),
            7 => self.absi(idx, w),
            _ => unreachable!(),
        }
    }

    // --- Opérations ---

    #[inline(always)]
    fn adc(&mut self, v: u8) {
        let r = self.cpu.a as u16 + v as u16 + (self.cpu.p & C) as u16;
        self.flag(C, r > 0xFF);
        self.flag(V, !(self.cpu.a ^ v) & (self.cpu.a ^ r as u8) & 0x80 != 0);
        self.cpu.a = r as u8;
        self.nz(self.cpu.a);
    }
    #[inline(always)]
    fn cmp(&mut self, r: u8, v: u8) {
        self.flag(C, r >= v);
        self.nz(r.wrapping_sub(v));
    }
    #[inline(always)]
    fn set_a(&mut self, v: u8) {
        self.cpu.a = v;
        self.nz(v);
    }
    #[inline(always)]
    fn alu(&mut self, kind: u8, v: u8) {
        match kind {
            0 => self.set_a(self.cpu.a | v),
            1 => self.set_a(self.cpu.a & v),
            2 => self.set_a(self.cpu.a ^ v),
            3 => self.adc(v),
            5 => self.set_a(v),
            6 => self.cmp(self.cpu.a, v),
            7 => self.adc(!v),
            _ => unreachable!(),
        }
    }
    /// ASL, ROL, LSR, ROR, DEC, INC selon les bits 5 à 7.
    #[inline(always)]
    fn shift_op(&mut self, kind: u8, v: u8) -> u8 {
        let c = self.cpu.p & C;
        let r = match kind {
            0 | 1 => {
                self.flag(C, v & 0x80 != 0);
                v << 1 | if kind == 1 { c } else { 0 }
            }
            2 | 3 => {
                self.flag(C, v & 1 != 0);
                v >> 1 | if kind == 3 { c << 7 } else { 0 }
            }
            6 => v.wrapping_sub(1),
            _ => v.wrapping_add(1),
        };
        self.nz(r);
        r
    }
    #[inline(always)]
    fn rmw(&mut self, kind: u8, a: u16) -> u8 {
        let v = self.rd(a);
        self.wr(a, v);
        let r = self.shift_op(kind, v);
        self.wr(a, r);
        r
    }
    #[inline(always)]
    fn branch(&mut self, taken: bool) {
        let off = self.imm() as i8;
        if taken {
            // Un saut sans changement de page retarde l'interruption d'une instruction.
            if self.cpu.run_irq && !self.cpu.prev_run_irq {
                self.cpu.run_irq = false;
            }
            self.idle();
            let pc = self.cpu.pc;
            let to = pc.wrapping_add(off as u16);
            if (to ^ pc) & 0xFF00 != 0 {
                self.rd((pc & 0xFF00) | (to & 0xFF));
            }
            self.cpu.pc = to;
        }
    }
    fn interrupt(&mut self, brk: bool) {
        if !brk {
            self.idle();
            self.idle();
        }
        let pc = self.cpu.pc;
        self.push((pc >> 8) as u8);
        self.push(pc as u8);
        // Un NMI arrivé ici détourne l'IRQ ou le BRK en cours.
        let nmi = self.cpu.need_nmi;
        if nmi {
            self.cpu.need_nmi = false;
        }
        let p = self.cpu.p | U | if brk { B } else { 0 };
        self.push(p);
        self.cpu.p |= I;
        let vec = if nmi { 0xFFFA } else { 0xFFFE };
        self.cpu.pc = self.rd(vec) as u16 | (self.rd(vec + 1) as u16) << 8;
        if brk {
            // La première instruction du gestionnaire passe avant un NMI.
            self.cpu.prev_need_nmi = false;
        }
    }
    /// SHA/SHX/SHY/TAS : la valeur est mêlée à l'octet haut de l'adresse.
    fn store_high(&mut self, base: u16, idx: u8, v: u8) {
        let a = base.wrapping_add(idx as u16);
        let crossed = (a ^ base) & 0xFF00 != 0;
        let before = self.cpu.cycles;
        self.rd((base & 0xFF00) | (a & 0xFF));
        // Un DMA pendant la lecture supprime le masque par l'octet haut.
        let dma = self.cpu.cycles - before > 1;
        let hi = (base >> 8) as u8;
        let r = if dma { v } else { v & hi.wrapping_add(1) };
        let hi = if crossed { (a >> 8) as u8 & v } else { (a >> 8) as u8 };
        self.wr((hi as u16) << 8 | (a & 0xFF), r);
    }

    pub(crate) fn step(&mut self) {
        let op = self.imm();
        self.execute(op);
        if self.cpu.prev_run_irq || self.cpu.prev_need_nmi {
            self.interrupt(false);
        }
    }

    #[inline(always)]
    fn execute(&mut self, op: u8) {
        let kind = op >> 5;
        match op {
            // Sauts et pile
            0x00 => {
                self.imm();
                self.interrupt(true);
            }
            0x20 => {
                let lo = self.imm() as u16;
                self.rd(0x100 | self.cpu.sp as u16);
                let pc = self.cpu.pc;
                self.push((pc >> 8) as u8);
                self.push(pc as u8);
                self.cpu.pc = lo | (self.rd(pc) as u16) << 8;
            }
            0x40 => {
                self.idle();
                self.rd(0x100 | self.cpu.sp as u16);
                self.cpu.p = self.pop() & !B | U;
                self.cpu.pc = self.pop() as u16 | (self.pop() as u16) << 8;
            }
            0x60 => {
                self.idle();
                self.rd(0x100 | self.cpu.sp as u16);
                self.cpu.pc = self.pop() as u16 | (self.pop() as u16) << 8;
                self.imm();
            }
            0x4C => self.cpu.pc = self.imm16(),
            0x6C => {
                let a = self.imm16();
                self.cpu.pc = self.rd(a) as u16 | (self.rd((a & 0xFF00) | (a.wrapping_add(1) & 0xFF)) as u16) << 8;
            }
            0x08 => {
                self.idle();
                self.push(self.cpu.p | B | U);
            }
            0x28 => {
                self.idle();
                self.rd(0x100 | self.cpu.sp as u16);
                self.cpu.p = self.pop() & !B | U;
            }
            0x48 => {
                self.idle();
                self.push(self.cpu.a);
            }
            0x68 => {
                self.idle();
                self.rd(0x100 | self.cpu.sp as u16);
                let v = self.pop();
                self.set_a(v);
            }
            // Branchements : N, V, C, Z puis valeur attendue
            0x10 | 0x30 | 0x50 | 0x70 | 0x90 | 0xB0 | 0xD0 | 0xF0 => {
                let f = [N, V, C, Z][(op >> 6) as usize];
                self.branch((self.cpu.p & f != 0) == (op & 0x20 != 0));
            }
            // Drapeaux
            0x18 | 0x38 => {
                self.idle();
                self.flag(C, op & 0x20 != 0);
            }
            0x58 | 0x78 => {
                self.idle();
                self.flag(I, op & 0x20 != 0);
            }
            0xB8 => {
                self.idle();
                self.flag(V, false);
            }
            0xD8 | 0xF8 => {
                self.idle();
                self.flag(D, op & 0x20 != 0);
            }
            // Registres
            0x88 => {
                self.idle();
                self.cpu.y = self.cpu.y.wrapping_sub(1);
                self.nz(self.cpu.y);
            }
            0xC8 => {
                self.idle();
                self.cpu.y = self.cpu.y.wrapping_add(1);
                self.nz(self.cpu.y);
            }
            0xE8 => {
                self.idle();
                self.cpu.x = self.cpu.x.wrapping_add(1);
                self.nz(self.cpu.x);
            }
            0xCA => {
                self.idle();
                self.cpu.x = self.cpu.x.wrapping_sub(1);
                self.nz(self.cpu.x);
            }
            0x8A => {
                self.idle();
                self.set_a(self.cpu.x);
            }
            0x98 => {
                self.idle();
                self.set_a(self.cpu.y);
            }
            0xA8 => {
                self.idle();
                self.cpu.y = self.cpu.a;
                self.nz(self.cpu.y);
            }
            0xAA => {
                self.idle();
                self.cpu.x = self.cpu.a;
                self.nz(self.cpu.x);
            }
            0xBA => {
                self.idle();
                self.cpu.x = self.cpu.sp;
                self.nz(self.cpu.x);
            }
            0x9A => {
                self.idle();
                self.cpu.sp = self.cpu.x;
            }
            // BIT, STY, LDY, CPY, CPX
            0x24 | 0x2C => {
                let a = if op == 0x24 { self.zp() } else { self.imm16() };
                let v = self.rd(a);
                self.cpu.p = self.cpu.p & !(N | V | Z) | (v & (N | V)) | if v & self.cpu.a == 0 { Z } else { 0 };
            }
            0x84 | 0x8C | 0x94 => {
                let a = self.addr_y_col(op);
                self.wr(a, self.cpu.y);
            }
            0xA0 | 0xA4 | 0xAC | 0xB4 | 0xBC => {
                let v = if op == 0xA0 {
                    self.imm()
                } else {
                    let a = self.addr_y_col(op);
                    self.rd(a)
                };
                self.cpu.y = v;
                self.nz(v);
            }
            0xC0 | 0xC4 | 0xCC | 0xE0 | 0xE4 | 0xEC => {
                let v = if op & 0x1F == 0 {
                    self.imm()
                } else {
                    let a = self.addr_y_col(op);
                    self.rd(a)
                };
                self.cmp(if op & 0x20 == 0 { self.cpu.y } else { self.cpu.x }, v);
            }
            // STX, LDX
            0x86 | 0x8E | 0x96 => {
                let a = self.addr_x_col(op);
                self.wr(a, self.cpu.x);
            }
            0xA2 | 0xA6 | 0xAE | 0xB6 | 0xBE => {
                let v = if op == 0xA2 {
                    self.imm()
                } else {
                    let a = self.addr_x_col(op);
                    self.rd(a)
                };
                self.cpu.x = v;
                self.nz(v);
            }
            // Accumulateur
            0x0A | 0x2A | 0x4A | 0x6A => {
                self.idle();
                self.cpu.a = self.shift_op(kind, self.cpu.a);
            }
            // NOP, documentés ou non
            0xEA | 0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => self.idle(),
            0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => {
                self.imm();
            }
            0x04 | 0x44 | 0x64 | 0x0C | 0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 | 0x1C | 0x3C | 0x5C | 0x7C | 0xDC
            | 0xFC => {
                let a = self.addr_y_col(op);
                self.rd(a);
            }
            // Blocage du processeur
            0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xB2 | 0xD2 | 0xF2 => {
                self.cpu.jammed = true;
                self.cpu.pc = self.cpu.pc.wrapping_sub(1);
                self.idle();
            }
            // Colonne « 01 »
            0x81 | 0x85 | 0x8D | 0x91 | 0x95 | 0x99 | 0x9D => {
                let a = self.addr_alu(op, true, self.cpu.x);
                self.wr(a, self.cpu.a);
            }
            _ if op & 3 == 1 => {
                let v = if op & 0x1C == 0x08 {
                    self.imm()
                } else {
                    let a = self.addr_alu(op, false, self.cpu.x);
                    self.rd(a)
                };
                self.alu(kind, v);
            }
            // Lecture-modification-écriture
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x36 | 0x3E | 0x46 | 0x4E | 0x56 | 0x5E | 0x66 | 0x6E | 0x76
            | 0x7E | 0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let a = self.addr_alu(op, true, self.cpu.x);
                self.rmw(kind, a);
            }
            // Colonne « 11 », non documentée
            0x0B | 0x2B => {
                let v = self.imm();
                self.set_a(self.cpu.a & v);
                self.flag(C, self.cpu.a & 0x80 != 0);
            }
            0x4B => {
                let v = self.imm() & self.cpu.a;
                self.cpu.a = self.shift_op(2, v);
            }
            0x6B => {
                let v = self.imm() & self.cpu.a;
                let r = v >> 1 | (self.cpu.p & C) << 7;
                self.set_a(r);
                self.flag(C, r & 0x40 != 0);
                self.flag(V, (r >> 6 ^ r >> 5) & 1 != 0);
            }
            0x8B => {
                let v = self.imm();
                self.set_a((self.cpu.a | 0xEE) & self.cpu.x & v);
            }
            0xAB => {
                let v = self.imm();
                self.set_a(v);
                self.cpu.x = v;
            }
            0xCB => {
                let v = self.imm();
                let ax = self.cpu.a & self.cpu.x;
                self.cmp(ax, v);
                self.cpu.x = ax.wrapping_sub(v);
            }
            0xEB => {
                let v = self.imm();
                self.adc(!v);
            }
            0x83 | 0x87 | 0x8F | 0x97 => {
                let a = self.addr_alu(op, true, self.cpu.y);
                self.wr(a, self.cpu.a & self.cpu.x);
            }
            0x93 => {
                let base = self.izy_base();
                self.store_high(base, self.cpu.y, self.cpu.a & self.cpu.x);
            }
            0x9F => {
                let base = self.imm16();
                self.store_high(base, self.cpu.y, self.cpu.a & self.cpu.x);
            }
            0x9B => {
                let base = self.imm16();
                self.cpu.sp = self.cpu.a & self.cpu.x;
                self.store_high(base, self.cpu.y, self.cpu.sp);
            }
            0x9C => {
                let base = self.imm16();
                self.store_high(base, self.cpu.x, self.cpu.y);
            }
            0x9E => {
                let base = self.imm16();
                self.store_high(base, self.cpu.y, self.cpu.x);
            }
            0xBB => {
                let a = self.absi(self.cpu.y, false);
                let v = self.rd(a) & self.cpu.sp;
                self.cpu.sp = v;
                self.cpu.x = v;
                self.set_a(v);
            }
            0xA3 | 0xA7 | 0xAF | 0xB3 | 0xB7 | 0xBF => {
                let a = self.addr_alu(op, false, self.cpu.y);
                let v = self.rd(a);
                self.cpu.x = v;
                self.set_a(v);
            }
            _ => {
                // SLO, RLA, SRE, RRA, DCP, ISC : décalage suivi de l'opération « 01 »
                let a = self.addr_alu(op, true, self.cpu.x);
                let r = self.rmw(kind, a);
                self.alu(kind, r);
            }
        }
    }
    #[inline(always)]
    fn addr_y_col(&mut self, op: u8) -> u16 {
        match op >> 2 & 7 {
            1 => self.zp(),
            3 => self.imm16(),
            5 => self.zpi(self.cpu.x),
            _ => self.absi(self.cpu.x, false),
        }
    }
    #[inline(always)]
    fn addr_x_col(&mut self, op: u8) -> u16 {
        match op >> 2 & 7 {
            1 => self.zp(),
            3 => self.imm16(),
            5 => self.zpi(self.cpu.y),
            _ => self.absi(self.cpu.y, false),
        }
    }
}
