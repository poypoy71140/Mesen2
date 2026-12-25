//! Processeur d'image 2C02 (NTSC), 2C07 (PAL) et Dendy, simulé point par point.

use crate::cart::Cart;
use crate::persist;
use crate::region::Region;
use crate::state::State;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 240;

/// Étale les 8 bits d'un plan graphique sur 8 quartets.
const SPREAD: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut b = 0;
        while b < 8 {
            if i >> b & 1 != 0 {
                t[i] |= 1 << (b * 4);
            }
            b += 1;
        }
        i += 1;
    }
    t
};

const SPR_BEHIND: u8 = 0x20;
const SPR_ZERO: u8 = 0x40;

pub struct Ppu {
    /// Index de palette (6 bits) + accentuation (3 bits) par pixel.
    pub frame: Box<[u16; WIDTH * HEIGHT]>,
    pub frame_ready: bool,
    pub frame_count: u64,
    /// Ligne NMI vers le processeur.
    pub nmi: bool,

    // Calage selon la région
    pre_line: i32,
    nmi_line: i32,
    div: u64,
    clock: u64,
    skip_odd: bool,
    swap_emphasis: bool,

    pub line: i32,
    pub dot: i32,

    v: u16,
    t: u16,
    fine_x: u8,
    w: bool,

    // $2000 / $2001 décodés
    ctrl: u8,
    mask: u8,
    show_bg: bool,
    show_spr: bool,
    /// x minimum où le décor / les sprites sont visibles.
    bg_min: i32,
    spr_min: i32,
    gray: u8,
    emphasis: u16,
    rendering: bool,
    prev_rendering: bool,
    needs_update: bool,
    addr_delay: u8,
    ignore_read: u8,

    vblank: bool,
    prevent_vbl: bool,
    sprite0: bool,
    overflow: bool,

    read_buffer: u8,
    open_bus: u8,
    open_bus_stamp: [u64; 8],

    pub palette: [u8; 32],
    pub oam: [u8; 256],
    oam_addr: u8,
    oam_buf: u8,

    // Décor
    shift: u64,
    nt: u8,
    at: u8,
    lo: u8,
    next_tile: u32,

    // Sprites
    sec: [u8; 32],
    sec_addr: u8,
    eval_n: u8,
    eval_m: u8,
    in_range: bool,
    eval_done: bool,
    overflow_bug: u8,
    zero_next: bool,
    spr_found: u8,
    spr_lo: u8,
    spr_line: [u8; 256],
}

impl Ppu {
    pub fn new(region: Region) -> Self {
        let mut p = Ppu {
            frame: Box::new([0x0F; WIDTH * HEIGHT]),
            frame_ready: false,
            frame_count: 0,
            nmi: false,
            pre_line: 0,
            nmi_line: 0,
            div: 0,
            clock: 0,
            skip_odd: false,
            swap_emphasis: false,
            line: 0,
            dot: 340,
            v: 0,
            t: 0,
            fine_x: 0,
            w: false,
            ctrl: 0,
            mask: 0,
            show_bg: false,
            show_spr: false,
            bg_min: 256,
            spr_min: 256,
            gray: 0x3F,
            emphasis: 0,
            rendering: false,
            prev_rendering: false,
            needs_update: false,
            addr_delay: 0,
            ignore_read: 0,
            vblank: false,
            prevent_vbl: false,
            sprite0: false,
            overflow: false,
            read_buffer: 0,
            open_bus: 0,
            open_bus_stamp: [0; 8],
            palette: [
                0x09, 0x01, 0x00, 0x01, 0x00, 0x02, 0x02, 0x0D, 0x08, 0x10, 0x08, 0x24, 0x00, 0x00, 0x04, 0x2C, 0x09,
                0x01, 0x34, 0x03, 0x00, 0x04, 0x00, 0x14, 0x08, 0x3A, 0x00, 0x02, 0x00, 0x20, 0x2C, 0x08,
            ],
            oam: [0; 256],
            oam_addr: 0,
            oam_buf: 0,
            shift: 0,
            nt: 0,
            at: 0,
            lo: 0,
            next_tile: 0,
            sec: [0xFF; 32],
            sec_addr: 0,
            eval_n: 0,
            eval_m: 0,
            in_range: false,
            eval_done: false,
            overflow_bug: 0,
            zero_next: false,
            spr_found: 0,
            spr_lo: 0,
            spr_line: [0; 256],
        };
        p.set_region(region);
        p.line = p.pre_line;
        p
    }

    pub fn set_region(&mut self, r: Region) {
        let t = r.timing();
        self.pre_line = t.lines - 1;
        self.nmi_line = t.nmi_line;
        self.div = t.ppu_div;
        self.skip_odd = r == Region::Ntsc;
        self.swap_emphasis = r != Region::Ntsc;
        self.line = self.line.min(self.pre_line);
    }

    pub fn reset(&mut self) {
        self.ctrl = 0;
        self.w = false;
        self.t = 0;
        self.read_buffer = 0;
        self.nmi = false;
        self.write_mask(0);
        self.line = self.pre_line;
        self.dot = 340;
    }

    // --- Registres ---

    fn set_open_bus(&mut self, mask: u8, v: u8) {
        self.open_bus = (self.open_bus & !mask) | (v & mask);
        for b in 0..8 {
            if mask >> b & 1 != 0 {
                self.open_bus_stamp[b] = self.frame_count;
            }
        }
    }
    /// Les bits non pilotés retombent à 0 après une fraction de seconde.
    fn decayed_open_bus(&mut self) -> u8 {
        for b in 0..8 {
            if self.frame_count - self.open_bus_stamp[b] > 30 {
                self.open_bus &= !(1 << b);
            }
        }
        self.open_bus
    }

    fn on_render_lines(&self) -> bool {
        self.line < 240 || self.line == self.pre_line
    }

    pub fn read(&mut self, addr: u16, cart: &mut Cart) -> u8 {
        let bus = self.decayed_open_bus();
        cart.board.bus_clock = self.clock;
        match addr & 7 {
            2 => {
                let r = (self.vblank as u8) << 7 | (self.sprite0 as u8) << 6 | (self.overflow as u8) << 5;
                self.w = false;
                self.vblank = false;
                self.nmi = false;
                if self.line == self.nmi_line && self.dot == 0 {
                    self.prevent_vbl = true;
                }
                self.set_open_bus(0xE0, r);
                r | (bus & 0x1F)
            }
            4 => {
                let r = if self.line < 240 && self.rendering {
                    if self.dot >= 257 && self.dot <= 320 {
                        let step = ((self.dot - 257) % 8).min(3);
                        self.sec[((self.dot - 257) / 8 * 4 + step) as usize]
                    } else {
                        self.oam_buf
                    }
                } else {
                    self.oam[self.oam_addr as usize]
                };
                self.set_open_bus(0xFF, r);
                r
            }
            7 => {
                if self.ignore_read > 0 {
                    return bus;
                }
                self.ignore_read = 6;
                let a = self.v & 0x3FFF;
                let mut r = self.read_buffer;
                self.read_buffer = cart.ppu_read(a);
                if a >= 0x3F00 {
                    r = (self.palette[pal_index(a)] & self.gray) | (bus & 0xC0);
                    self.set_open_bus(0x3F, r);
                } else {
                    self.set_open_bus(0xFF, r);
                }
                self.after_data_access(cart);
                r
            }
            _ => bus,
        }
    }

    fn after_data_access(&mut self, cart: &mut Cart) {
        if self.on_render_lines() && self.rendering {
            self.inc_x();
            self.inc_y();
        } else {
            self.v = (self.v + if self.ctrl & 4 != 0 { 32 } else { 1 }) & 0x7FFF;
            cart.ppu_bus(self.v & 0x3FFF);
        }
    }

    pub fn write(&mut self, addr: u16, val: u8, cart: &mut Cart) {
        self.set_open_bus(0xFF, val);
        cart.board.bus_clock = self.clock;
        match addr & 7 {
            0 => {
                self.ctrl = val;
                self.t = (self.t & 0x73FF) | (val as u16 & 3) << 10;
                self.nmi = val & 0x80 != 0 && self.vblank;
            }
            1 => self.write_mask(val),
            3 => self.oam_addr = val,
            4 => {
                if self.on_render_lines() && self.rendering {
                    // En plein affichage l'écriture est perdue, seule l'adresse avance.
                    self.oam_addr = self.oam_addr.wrapping_add(4) & 0xFC;
                } else {
                    let v = if self.oam_addr & 3 == 2 { val & 0xE3 } else { val };
                    self.oam[self.oam_addr as usize] = v;
                    self.oam_addr = self.oam_addr.wrapping_add(1);
                }
            }
            5 => {
                let d = val as u16;
                if !self.w {
                    self.fine_x = val & 7;
                    self.t = (self.t & 0x7FE0) | d >> 3;
                } else {
                    self.t = (self.t & 0x0C1F) | (d & 7) << 12 | (d & 0xF8) << 2;
                }
                self.w = !self.w;
            }
            6 => {
                if !self.w {
                    self.t = (self.t & 0x00FF) | (val as u16 & 0x3F) << 8;
                } else {
                    self.t = (self.t & 0x7F00) | val as u16;
                    self.addr_delay = 3;
                    self.needs_update = true;
                }
                self.w = !self.w;
            }
            7 => {
                let a = self.v & 0x3FFF;
                if a >= 0x3F00 {
                    let i = pal_index(a);
                    self.palette[i] = val & 0x3F;
                    if i & 3 == 0 {
                        self.palette[i ^ 0x10] = val & 0x3F;
                    }
                } else if self.rendering && self.on_render_lines() {
                    // Pendant l'affichage, c'est l'octet bas de l'adresse qui part.
                    cart.ppu_write(a, a as u8);
                } else {
                    cart.ppu_write(a, val);
                }
                self.after_data_access(cart);
            }
            _ => {}
        }
    }

    fn write_mask(&mut self, val: u8) {
        self.mask = val;
        self.show_bg = val & 0x08 != 0;
        self.show_spr = val & 0x10 != 0;
        self.bg_min = if !self.show_bg { 256 } else if val & 2 != 0 { 0 } else { 8 };
        self.spr_min = if !self.show_spr { 256 } else if val & 4 != 0 { 0 } else { 8 };
        self.gray = if val & 1 != 0 { 0x30 } else { 0x3F };
        let mut e = val >> 5;
        if self.swap_emphasis {
            e = (e & 4) | (e & 1) << 1 | (e >> 1 & 1);
        }
        self.emphasis = (e as u16) << 6;
        self.needs_update = true;
    }

    // --- Adresses de défilement ---

    #[inline]
    fn inc_x(&mut self) {
        if self.v & 0x1F == 31 {
            self.v = (self.v & !0x1F) ^ 0x400;
        } else {
            self.v += 1;
        }
    }
    #[inline]
    fn inc_y(&mut self) {
        if self.v & 0x7000 != 0x7000 {
            self.v += 0x1000;
        } else {
            self.v &= !0x7000;
            let y = self.v >> 5 & 0x1F;
            let ny = match y {
                29 => {
                    self.v ^= 0x800;
                    0
                }
                31 => 0,
                _ => y + 1,
            };
            self.v = (self.v & !0x3E0) | ny << 5;
        }
    }

    // --- Horloge ---

    #[inline]
    pub fn run(&mut self, master: u64, cart: &mut Cart) {
        while self.clock + self.div <= master {
            if self.dot & 7 == 0 && self.clock + 8 * self.div <= master && !self.needs_update && self.run_block(cart) {
                continue;
            }
            if self.line >= 240 && self.line < self.pre_line && self.skip_blank(master) {
                continue;
            }
            self.clock += self.div;
            cart.board.bus_clock = self.clock;
            self.step(cart);
        }
    }

    /// Horloge à partir de laquelle il faut rappeler `run` pour ne manquer aucun
    /// événement visible du processeur (interruption, fin d'image).
    pub fn next_due(&self, cart: &Cart) -> u64 {
        let hooks = &cart.board.hooks;
        if hooks.ppu_read || (hooks.ppu_bus && self.needs_update) {
            return 0;
        }
        let pos = self.line * 341 + self.dot;
        let vblank = self.nmi_line * 341 + 1;
        let end = self.pre_line * 341 + 1;
        let mut n = if pos < 240 * 341 {
            240 * 341 - pos
        } else if pos < vblank {
            vblank - pos
        } else if pos < end {
            end - pos
        } else {
            (self.pre_line + 1 + 240) * 341 - pos
        };
        if hooks.ppu_bus && self.on_render_lines() {
            n = n.min(cart.mapper.quiet_lines().min(400) as i32 * 341);
        }
        // Un point d'avance : une image NTSC sur deux est plus courte d'un point.
        self.clock + (n - 1).max(0) as u64 * self.div
    }

    /// Entre deux images il ne se passe rien : on saute à la fin de la ligne.
    #[inline]
    fn skip_blank(&mut self, master: u64) -> bool {
        if self.needs_update || self.ignore_read > 0 || (self.line == self.nmi_line && self.dot == 0) {
            return false;
        }
        let n = ((master - self.clock) / self.div).min((340 - self.dot) as u64);
        self.dot += n as i32;
        self.clock += n * self.div;
        n > 0
    }

    /// Huit points d'un coup, soit une tuile. Même résultat que huit fois `step`.
    #[inline]
    fn run_block(&mut self, cart: &mut Cart) -> bool {
        if self.line >= 240 {
            return false;
        }
        let d = self.dot;
        if !self.rendering {
            if d >= 256 {
                return false;
            }
            for x in d..d + 8 {
                self.pixel(x);
            }
        } else if d < 256 {
            self.pixels8(d as usize);
            self.fetch8(cart);
            if d == 248 {
                self.inc_y();
            }
            self.evaluate8(d);
        } else if d < 320 {
            if d == 256 {
                self.start_sprites();
            }
            self.oam_addr = 0;
            let i = (d - 256) >> 3;
            if cart.board.hooks.ppu_bus {
                for k in [0, 2, 4, 6] {
                    cart.board.bus_clock = self.clock + (k + 1) as u64 * self.div;
                    self.fetch_sprite(i * 8 + k, cart);
                }
            } else if i < self.spr_found as i32 {
                self.fetch_sprite(i * 8 + 4, cart);
                self.fetch_sprite(i * 8 + 6, cart);
            }
        } else if d < 336 {
            if d == 320 {
                self.oam_buf = self.sec[0];
            }
            self.fetch8(cart);
        } else {
            return false;
        }
        self.dot += 8;
        self.clock += 8 * self.div;
        self.ignore_read = self.ignore_read.saturating_sub(8);
        true
    }

    #[inline]
    fn fetch8(&mut self, cart: &mut Cart) {
        let v = self.v;
        let t = self.clock;
        cart.board.bus_clock = t + self.div;
        self.nt = cart.ppu_read(0x2000 | (v & 0xFFF));
        cart.board.bus_clock = t + 3 * self.div;
        let a = cart.ppu_read(0x23C0 | (v & 0xC00) | (v >> 4 & 0x38) | (v >> 2 & 7));
        self.at = a >> ((v >> 4 & 4) | (v & 2)) & 3;
        let at = self.bg_addr();
        cart.board.bus_clock = t + 5 * self.div;
        self.lo = cart.ppu_read(at);
        cart.board.bus_clock = t + 7 * self.div;
        let hi = cart.ppu_read(at | 8);
        self.next_tile = SPREAD[self.lo as usize] | SPREAD[hi as usize] << 1 | self.at as u32 * 0x4444_4444;
        self.shift = self.shift << 32 | self.next_tile as u64;
        self.inc_x();
    }

    #[inline]
    fn pixels8(&mut self, x: usize) {
        let bits = if x as i32 >= self.bg_min { (self.shift << (4 * self.fine_x as u32) >> 32) as u32 } else { 0 };
        let spr: [u8; 8] = self.spr_line[x..x + 8].try_into().unwrap();
        let start = self.line as usize * WIDTH + x;
        if spr != [0; 8] && x as i32 >= self.spr_min {
            for (j, s) in spr.into_iter().enumerate() {
                let c = (bits >> (28 - 4 * j)) as u8 & 0xF;
                let mut idx = if c & 3 != 0 { c } else { 0 };
                if s != 0 {
                    if s & SPR_ZERO != 0 && idx != 0 && x + j != 255 {
                        self.sprite0 = true;
                    }
                    if idx == 0 || s & SPR_BEHIND == 0 {
                        idx = s & 0x1F;
                    }
                }
                self.frame[start + j] = (self.palette[idx as usize] & self.gray) as u16 | self.emphasis;
            }
            return;
        }
        let out: &mut [u16; 8] = (&mut self.frame[start..start + 8]).try_into().unwrap();
        for (j, o) in out.iter_mut().enumerate() {
            let c = (bits >> (28 - 4 * j)) as usize & 0xF;
            let idx = if c & 3 != 0 { c } else { 0 };
            *o = (self.palette[idx] & self.gray) as u16 | self.emphasis;
        }
    }

    #[inline]
    fn evaluate8(&mut self, d: i32) {
        if d < 64 {
            self.oam_buf = 0xFF;
            self.sec[d as usize / 2..d as usize / 2 + 4].fill(0xFF);
            return;
        }
        let height = self.sprite_height();
        let mut dot = d + 1;
        while dot <= d + 8 {
            // Cas le plus fréquent : un sprite qui n'est pas sur cette ligne.
            if dot > 66 && !self.eval_done && !self.in_range && self.sec_addr < 32 {
                let y = self.oam[(self.eval_n << 2 | self.eval_m) as usize];
                if self.line < y as i32 || self.line >= y as i32 + height {
                    self.oam_buf = y;
                    self.sec[self.sec_addr as usize] = y;
                    self.eval_m = 0;
                    self.next_eval();
                    dot += 2;
                    continue;
                }
            }
            self.evaluate(dot);
            self.evaluate(dot + 1);
            dot += 2;
        }
    }

    #[inline]
    fn step(&mut self, cart: &mut Cart) {
        if self.dot < 340 {
            self.dot += 1;
            if self.line < 240 || self.line == self.pre_line {
                self.render_dot(cart);
            } else if self.dot == 1 && self.line == self.nmi_line {
                if !self.prevent_vbl {
                    self.vblank = true;
                    self.nmi = self.ctrl & 0x80 != 0;
                }
                self.prevent_vbl = false;
            }
        } else {
            self.dot = 0;
            self.line += 1;
            if self.line > self.pre_line {
                self.line = 0;
            } else if self.line == 240 {
                self.frame_ready = true;
                self.frame_count += 1;
                cart.ppu_bus(self.v & 0x3FFF);
            }
            if self.rendering && self.line < 240 {
                // Point de repos : l'adresse du décor est déjà sur le bus.
                cart.ppu_bus(self.bg_addr());
            }
        }
        if self.needs_update {
            self.delayed_update(cart);
        }
        if self.ignore_read > 0 {
            self.ignore_read -= 1;
        }
    }

    /// Effets qui arrivent un ou plusieurs points après l'écriture.
    #[cold]
    fn delayed_update(&mut self, cart: &mut Cart) {
        self.needs_update = false;
        let on = self.show_bg || self.show_spr;
        self.prev_rendering = self.rendering;
        if self.rendering != on {
            self.rendering = on;
            if !on && self.on_render_lines() {
                cart.ppu_bus(self.v & 0x3FFF);
            }
        }
        if self.addr_delay > 0 {
            self.addr_delay -= 1;
            if self.addr_delay == 0 {
                self.v = self.t;
                if !self.rendering || !self.on_render_lines() {
                    cart.ppu_bus(self.v & 0x3FFF);
                }
            } else {
                self.needs_update = true;
            }
        }
        if self.prev_rendering != self.rendering {
            self.needs_update = true;
        }
    }

    #[inline]
    fn render_dot(&mut self, cart: &mut Cart) {
        let dot = self.dot;
        if dot <= 256 {
            if self.line < 240 {
                self.pixel(dot - 1);
            } else if dot == 1 {
                self.vblank = false;
                self.sprite0 = false;
                self.overflow = false;
                self.nmi = false;
            }
            if self.rendering {
                self.fetch(cart);
                if dot == 256 {
                    self.inc_y();
                }
                if self.line < 240 {
                    self.evaluate(dot);
                }
            }
            return;
        }
        if !self.rendering {
            if dot == 257 {
                self.spr_line = [0; 256];
                self.spr_found = 0;
            }
            return;
        }
        if dot <= 320 {
            if dot == 257 {
                self.start_sprites();
            }
            self.oam_addr = 0;
            self.fetch_sprite(dot - 257, cart);
            if self.line == self.pre_line && dot >= 280 && dot <= 304 {
                self.v = (self.v & 0x41F) | (self.t & !0x41F);
            }
        } else if dot <= 336 {
            if dot == 321 {
                self.oam_buf = self.sec[0];
            }
            self.fetch(cart);
        } else if dot == 337 || dot == 339 {
            self.nt = cart.ppu_read(0x2000 | (self.v & 0xFFF));
            if dot == 339 && self.line == self.pre_line && self.skip_odd && self.frame_count & 1 != 0 {
                // Une image NTSC sur deux est plus courte d'un point.
                self.dot = 340;
            }
        }
    }

    #[inline]
    fn fetch(&mut self, cart: &mut Cart) {
        self.shift <<= 4;
        match self.dot & 7 {
            1 => self.nt = cart.ppu_read(0x2000 | (self.v & 0xFFF)),
            3 => {
                let v = self.v;
                let a = cart.ppu_read(0x23C0 | (v & 0xC00) | (v >> 4 & 0x38) | (v >> 2 & 7));
                self.at = a >> ((v >> 4 & 4) | (v & 2)) & 3;
            }
            5 => self.lo = cart.ppu_read(self.bg_addr()),
            7 => {
                let hi = cart.ppu_read(self.bg_addr() | 8);
                self.next_tile = SPREAD[self.lo as usize] | SPREAD[hi as usize] << 1 | self.at as u32 * 0x4444_4444;
            }
            0 => {
                self.shift |= self.next_tile as u64;
                self.inc_x();
            }
            _ => {}
        }
    }
    #[inline]
    fn bg_addr(&self) -> u16 {
        (self.ctrl as u16 & 0x10) << 8 | (self.nt as u16) << 4 | self.v >> 12
    }

    #[inline]
    fn pixel(&mut self, x: i32) {
        let color = if self.rendering {
            let bg = if x >= self.bg_min { (self.shift >> (60 - 4 * self.fine_x as u32)) as u8 & 0xF } else { 0 };
            let mut idx = if bg & 3 != 0 { bg } else { 0 };
            if x >= self.spr_min {
                let s = self.spr_line[x as usize];
                if s != 0 {
                    if s & SPR_ZERO != 0 && idx != 0 && x != 255 {
                        self.sprite0 = true;
                    }
                    if idx == 0 || s & SPR_BEHIND == 0 {
                        idx = s & 0x1F;
                    }
                }
            }
            self.palette[idx as usize]
        } else if self.v & 0x3F00 == 0x3F00 {
            self.palette[pal_index(self.v)]
        } else {
            self.palette[0]
        };
        self.frame[self.line as usize * WIDTH + x as usize] = (color & self.gray) as u16 | self.emphasis;
    }

    // --- Sprites ---

    fn sprite_height(&self) -> i32 {
        if self.ctrl & 0x20 != 0 { 16 } else { 8 }
    }

    #[inline]
    fn evaluate(&mut self, dot: i32) {
        if dot <= 64 {
            self.oam_buf = 0xFF;
            if dot & 1 == 0 {
                self.sec[(dot as usize - 1) >> 1] = 0xFF;
            }
            return;
        }
        if dot == 65 {
            self.eval_n = self.oam_addr >> 2;
            self.eval_m = self.oam_addr & 3;
            self.sec_addr = 0;
            self.in_range = false;
            self.eval_done = false;
            self.overflow_bug = 0;
            self.zero_next = false;
        }
        if dot & 1 != 0 {
            self.oam_buf = self.oam[(self.eval_n << 2 | self.eval_m) as usize];
            return;
        }
        if self.eval_done {
            self.eval_n = (self.eval_n + 1) & 0x3F;
            if self.sec_addr >= 32 {
                self.oam_buf = self.sec[(self.sec_addr & 0x1F) as usize];
            }
            return;
        }
        let y = self.oam_buf as i32;
        if !self.in_range && self.line >= y && self.line < y + self.sprite_height() {
            self.in_range = true;
        }
        if self.sec_addr < 32 {
            self.sec[self.sec_addr as usize] = self.oam_buf;
            if self.in_range {
                if dot == 66 {
                    self.zero_next = true;
                }
                self.sec_addr += 1;
                self.eval_m += 1;
                if self.sec_addr & 3 == 0 {
                    self.in_range = false;
                    self.eval_m = 0;
                    self.next_eval();
                } else {
                    self.eval_m &= 3;
                }
            } else {
                self.eval_m = 0;
                self.next_eval();
            }
        } else {
            self.oam_buf = self.sec[(self.sec_addr & 0x1F) as usize];
            if self.in_range {
                self.overflow = true;
                self.eval_m += 1;
                if self.eval_m == 4 {
                    self.eval_m = 0;
                    self.eval_n = (self.eval_n + 1) & 0x3F;
                }
                if self.overflow_bug == 0 {
                    self.overflow_bug = 3;
                } else {
                    self.overflow_bug -= 1;
                    if self.overflow_bug == 0 {
                        self.eval_done = true;
                        self.eval_m = 0;
                    }
                }
            } else {
                // Bogue matériel : les deux compteurs avancent ensemble.
                self.eval_m = (self.eval_m + 1) & 3;
                self.next_eval();
            }
        }
    }
    fn next_eval(&mut self) {
        self.eval_n = (self.eval_n + 1) & 0x3F;
        if self.eval_n == 0 {
            self.eval_done = true;
        }
    }

    /// Point 257 : l'adresse horizontale est rechargée, les sprites de la ligne suivante arrivent.
    fn start_sprites(&mut self) {
        self.v = (self.v & !0x41F) | (self.t & 0x41F);
        self.spr_found = if self.line == self.pre_line { 0 } else { self.sec_addr >> 2 };
        self.spr_line = [0; 256];
    }
    fn fetch_sprite(&mut self, k: i32, cart: &mut Cart) {
        let i = (k >> 3) as usize;
        match k & 7 {
            0 => {
                cart.ppu_read(0x2000 | (self.v & 0xFFF));
            }
            2 => {
                cart.ppu_read(0x23C0 | (self.v & 0xFFF));
            }
            4 => self.spr_lo = cart.ppu_read(self.sprite_addr(i)),
            6 => {
                let hi = cart.ppu_read(self.sprite_addr(i) | 8);
                if i >= self.spr_found as usize {
                    return;
                }
                let attr = self.sec[i * 4 + 2];
                let x = self.sec[i * 4 + 3] as usize;
                let bits = SPREAD[self.spr_lo as usize] | SPREAD[hi as usize] << 1;
                let mut flags = 0x10 | (attr & 3) << 2;
                if attr & 0x20 != 0 {
                    flags |= SPR_BEHIND;
                }
                if i == 0 && self.zero_next {
                    flags |= SPR_ZERO;
                }
                for p in 0..8 {
                    let n = if attr & 0x40 != 0 { p } else { 7 - p };
                    let c = (bits >> (n * 4)) as u8 & 3;
                    if c != 0 && x + p < 256 && self.spr_line[x + p] == 0 {
                        self.spr_line[x + p] = flags | c;
                    }
                }
            }
            _ => {}
        }
    }
    fn sprite_addr(&self, i: usize) -> u16 {
        let s = &self.sec[i * 4..i * 4 + 4];
        let h = self.sprite_height();
        let (tile, mut row) = if i < self.spr_found as usize {
            (s[1] as u16, (self.line - s[0] as i32) as u16 & (h as u16 - 1))
        } else {
            (0xFF, 0)
        };
        if i < self.spr_found as usize && s[2] & 0x80 != 0 {
            row = h as u16 - 1 - row;
        }
        if h == 16 {
            (tile & 1) << 12 | (tile & 0xFE) << 4 | (row & 8) << 1 | (row & 7)
        } else {
            (self.ctrl as u16 & 8) << 9 | tile << 4 | row
        }
    }

    pub fn persist(&mut self, s: &mut State) {
        let mut mask = self.mask;
        persist!(s; self.frame_count, self.nmi, self.clock, self.line, self.dot, self.v, self.t, self.fine_x, self.w,
            self.ctrl, mask, self.rendering, self.prev_rendering, self.addr_delay, self.ignore_read,
            self.vblank, self.prevent_vbl, self.sprite0, self.overflow, self.read_buffer, self.open_bus,
            self.open_bus_stamp, self.palette, self.oam, self.oam_addr, self.oam_buf, self.shift, self.nt, self.at,
            self.lo, self.next_tile, self.sec, self.sec_addr, self.eval_n, self.eval_m, self.in_range, self.eval_done,
            self.overflow_bug, self.zero_next, self.spr_found, self.spr_lo, self.spr_line);
        let mut pending = self.needs_update;
        persist!(s; pending);
        if !s.is_saving() {
            self.write_mask(mask);
            self.needs_update = pending;
            for p in &mut self.palette {
                *p &= 0x3F;
            }
            let ok = (0..=self.pre_line).contains(&self.line)
                && (0..=340).contains(&self.dot)
                && self.sec_addr <= 32
                && self.spr_found <= 8
                && self.eval_n < 64
                && self.eval_m < 4
                && self.fine_x < 8;
            if !ok {
                s.failed = true;
            }
        }
    }
}

#[inline]
fn pal_index(a: u16) -> usize {
    let i = (a & 0x1F) as usize;
    if i & 0x13 == 0x10 { i & 0x0F } else { i }
}
