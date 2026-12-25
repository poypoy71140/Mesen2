//! Son du 2A03/2A07 : deux carrés, triangle, bruit et DMC.

use crate::blip::Blip;
use crate::region::Region;
use crate::state::State;
use crate::{persist, stateful};

const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22, 192, 24, 72, 26, 16,
    28, 32, 30,
];
const DUTY: [[u8; 8]; 4] =
    [[0, 1, 0, 0, 0, 0, 0, 0], [0, 1, 1, 0, 0, 0, 0, 0], [0, 1, 1, 1, 1, 0, 0, 0], [1, 0, 0, 1, 1, 1, 1, 1]];
const NOISE_NTSC: [u16; 16] = [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068];
const NOISE_PAL: [u16; 16] = [4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778];
const DMC_NTSC: [u16; 16] = [428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54];
const DMC_PAL: [u16; 16] = [398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50];
// Pas du séquenceur : [mode 4 temps, mode 5 temps]
const FRAME_NTSC: [[u32; 6]; 2] = [[7457, 14913, 22371, 29828, 29829, 29830], [7457, 14913, 22371, 29829, 37281, 37282]];
const FRAME_PAL: [[u32; 6]; 2] = [[8313, 16627, 24939, 33252, 33253, 33254], [8313, 16627, 24939, 33253, 41565, 41566]];

/// Décompte `n` tops d'un coup : (nouveau compteur, nombre de rechargements).
#[inline]
fn skip_timer(timer: u16, period: u16, n: u32) -> (u16, u32) {
    if n <= timer as u32 {
        return (timer - n as u16, 0);
    }
    let over = n - timer as u32 - 1;
    let len = period as u32 + 1;
    (period - (over % len) as u16, over / len + 1)
}

stateful! {
    #[derive(Default)]
    struct Length { count: u8, halt: bool, new_halt: bool, reload: u8, previous: u8, enabled: bool }
}
impl Length {
    fn load(&mut self, v: u8) {
        if self.enabled {
            self.reload = LENGTHS[(v >> 3) as usize];
            self.previous = self.count;
        }
    }
    fn enable(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.count = 0;
        }
    }
    fn tick(&mut self) {
        if self.count > 0 && !self.halt {
            self.count -= 1;
        }
    }
    /// Les écritures prennent effet après l'horloge du même cycle.
    fn settle(&mut self) {
        if self.reload != 0 {
            if self.count == self.previous {
                self.count = self.reload;
            }
            self.reload = 0;
        }
        self.halt = self.new_halt;
    }
}

stateful! {
    #[derive(Default)]
    struct Envelope { start: bool, constant: bool, volume: u8, divider: u8, decay: u8 }
}
impl Envelope {
    fn write(&mut self, v: u8) {
        self.constant = v & 0x10 != 0;
        self.volume = v & 0x0F;
    }
    fn tick(&mut self, looping: bool) {
        if self.start {
            self.start = false;
            self.decay = 15;
            self.divider = self.volume;
        } else if self.divider == 0 {
            self.divider = self.volume;
            if self.decay > 0 {
                self.decay -= 1;
            } else if looping {
                self.decay = 15;
            }
        } else {
            self.divider -= 1;
        }
    }
    fn level(&self) -> u8 {
        if self.constant { self.volume } else { self.decay }
    }
}

stateful! {
    /// Voie carrée ; sert aussi aux deux voies de la MMC5 (sans balayage).
    #[derive(Default)]
    pub struct Pulse {
        length: Length, env: Envelope, duty: u8, step: u8, period: u16, timer: u16,
        second: bool, sweep_on: bool, sweep_neg: bool, sweep_period: u8, sweep_shift: u8,
        sweep_div: u8, sweep_reload: bool, no_sweep: bool, pub out: u8,
    }
}
impl Pulse {
    pub fn without_sweep() -> Self {
        Pulse { no_sweep: true, ..Default::default() }
    }
    pub fn write(&mut self, reg: u16, v: u8) {
        match reg & 3 {
            0 => {
                self.duty = v >> 6;
                self.length.new_halt = v & 0x20 != 0;
                self.env.write(v);
            }
            1 => {
                self.sweep_on = v & 0x80 != 0;
                self.sweep_period = v >> 4 & 7;
                self.sweep_neg = v & 8 != 0;
                self.sweep_shift = v & 7;
                self.sweep_reload = true;
            }
            2 => self.period = (self.period & 0x700) | v as u16,
            _ => {
                self.period = (self.period & 0xFF) | (v as u16 & 7) << 8;
                self.length.load(v);
                self.step = 0;
                self.env.start = true;
            }
        }
        self.update();
    }
    pub fn enable(&mut self, on: bool) {
        self.length.enable(on);
        self.update();
    }
    pub fn active(&self) -> bool {
        self.length.count > 0
    }
    fn target(&self) -> u16 {
        let d = self.period >> self.sweep_shift;
        if self.sweep_neg {
            // La première voie soustrait un de plus que la seconde.
            self.period.wrapping_sub(d).wrapping_sub(!self.second as u16)
        } else {
            self.period + d
        }
    }
    fn muted(&self) -> bool {
        !self.no_sweep && (self.period < 8 || (!self.sweep_neg && self.target() > 0x7FF))
    }
    fn update(&mut self) {
        let on = self.length.count > 0 && !self.muted() && DUTY[self.duty as usize][self.step as usize] != 0;
        self.out = if on { self.env.level() } else { 0 };
    }
    /// Vrai si la voie est muette quel que soit son pas.
    #[inline]
    fn idle(&self) -> bool {
        self.length.count == 0 || self.env.level() == 0 || self.muted()
    }
    /// Avance d'un coup de `n` appels à `clock` qui ne changent pas la sortie.
    #[inline]
    fn skip(&mut self, n: u32) {
        let (t, wraps) = skip_timer(self.timer, self.period, n);
        self.timer = t;
        self.step = self.step.wrapping_sub(wraps as u8) & 7;
    }
    /// À appeler un cycle processeur sur deux.
    #[inline]
    pub fn clock(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            self.step = self.step.wrapping_sub(1) & 7;
            self.update();
        } else {
            self.timer -= 1;
        }
    }
    pub fn quarter(&mut self) {
        self.env.tick(self.length.halt);
        self.update();
    }
    pub fn half(&mut self) {
        self.length.tick();
        if !self.no_sweep {
            if self.sweep_div == 0 && self.sweep_on && self.sweep_shift > 0 && !self.muted() {
                self.period = self.target() & 0x7FF;
            }
            if self.sweep_div == 0 || self.sweep_reload {
                self.sweep_div = self.sweep_period;
                self.sweep_reload = false;
            } else {
                self.sweep_div -= 1;
            }
        }
        self.update();
    }
    pub fn settle(&mut self) {
        self.length.settle();
        self.update();
    }
}

stateful! {
    #[derive(Default)]
    struct Triangle {
        length: Length, period: u16, timer: u16, step: u8, linear: u8, linear_load: u8,
        linear_reload: bool, control: bool, out: u8,
    }
}
impl Triangle {
    #[inline]
    fn idle(&self) -> bool {
        self.length.count == 0 || self.linear == 0 || self.period < 2
    }
    #[inline]
    fn skip(&mut self, n: u32) {
        self.timer = skip_timer(self.timer, self.period, n).0;
    }
    #[inline]
    fn clock(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            // Une période minuscule donne un ultrason : on garde le niveau courant.
            if self.length.count > 0 && self.linear > 0 && self.period >= 2 {
                self.step = (self.step + 1) & 31;
                self.out = if self.step < 16 { 15 - self.step } else { self.step - 16 };
            }
        } else {
            self.timer -= 1;
        }
    }
    fn quarter(&mut self) {
        if self.linear_reload {
            self.linear = self.linear_load;
        } else if self.linear > 0 {
            self.linear -= 1;
        }
        if !self.control {
            self.linear_reload = false;
        }
    }
}

stateful! {
    #[derive(Default)]
    struct Noise { length: Length, env: Envelope, period: u16, timer: u16, shift: u16, short: bool, out: u8 }
}
impl Noise {
    #[inline]
    fn idle(&self) -> bool {
        self.length.count == 0 || self.env.level() == 0
    }
    #[inline]
    fn skip(&mut self, n: u32) {
        let (t, wraps) = skip_timer(self.timer, self.period, n);
        self.timer = t;
        for _ in 0..wraps {
            self.shift_once();
        }
    }
    #[inline]
    fn shift_once(&mut self) {
        let fb = (self.shift ^ self.shift >> if self.short { 6 } else { 1 }) & 1;
        self.shift = self.shift >> 1 | fb << 14;
    }
    fn update(&mut self) {
        self.out = if self.length.count > 0 && self.shift & 1 == 0 { self.env.level() } else { 0 };
    }
    #[inline]
    fn clock(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            self.shift_once();
            self.update();
        } else {
            self.timer -= 1;
        }
    }
}

stateful! {
    #[derive(Default)]
    pub struct Dmc {
        irq_on: bool, looping: bool, period: u16, timer: u16, start_addr: u16, length: u16,
        pub addr: u16, remaining: u16, buffer: u8, full: bool, shift: u8, bits: u8, silent: bool,
        out: u8, pub irq: bool, start_delay: u8, stop_delay: u8,
        /// 1 = lancer un transfert, 2 = l'annuler ; lu par le processeur.
        pub event: u8,
    }
}
impl Dmc {
    fn restart(&mut self) {
        self.addr = self.start_addr;
        self.remaining = self.length;
    }
    /// Octet rapporté par le transfert DMA.
    pub fn fill(&mut self, v: u8) {
        if self.remaining == 0 {
            return;
        }
        self.buffer = v;
        self.full = true;
        self.addr = if self.addr == 0xFFFF { 0x8000 } else { self.addr + 1 };
        self.remaining -= 1;
        if self.remaining == 0 {
            if self.looping {
                self.restart();
            } else if self.irq_on {
                self.irq = true;
            }
        }
    }
    fn set_enabled(&mut self, on: bool, odd: bool) {
        let delay = if odd { 3 } else { 2 };
        if !on {
            if self.stop_delay == 0 {
                self.stop_delay = delay;
            }
        } else if self.remaining == 0 {
            self.restart();
            self.start_delay = delay;
        }
    }
    #[inline]
    fn clock(&mut self) {
        if self.stop_delay | self.start_delay != 0 {
            self.delays();
        }
        if self.timer != 0 {
            self.timer -= 1;
            return;
        }
        self.timer = self.period;
        if !self.silent {
            if self.shift & 1 != 0 {
                if self.out <= 125 {
                    self.out += 2;
                }
            } else if self.out >= 2 {
                self.out -= 2;
            }
            self.shift >>= 1;
        }
        self.bits -= 1;
        if self.bits == 0 {
            self.bits = 8;
            self.silent = !self.full;
            if self.full {
                self.shift = self.buffer;
                self.full = false;
                if self.remaining > 0 {
                    self.event = 1;
                }
            }
        }
    }
    #[cold]
    fn delays(&mut self) {
        if self.stop_delay > 0 {
            self.stop_delay -= 1;
            if self.stop_delay == 0 {
                self.remaining = 0;
                self.event = 2;
            }
        }
        if self.start_delay > 0 {
            self.start_delay -= 1;
            if self.start_delay == 0 && !self.full && self.remaining > 0 {
                self.event = 1;
            }
        }
    }
}

pub struct Apu {
    pulse: [Pulse; 2],
    triangle: Triangle,
    noise: Noise,
    pub dmc: Dmc,
    pub frame_irq: bool,
    irq_inhibit: bool,
    five_step: bool,
    frame_cycle: u32,
    frame_step: u8,
    /// Écriture de $4017 en attente : (valeur, délai).
    pending: u8,
    pending_delay: u8,
    block_tick: u8,
    settle: bool,
    /// Dernière écriture de $4017, rejouée au redémarrage.
    last_4017: u8,
    pal: bool,
    mixed: u32,
    last_exp: f32,
    pub blip: Blip,
    pulse_mix: [f32; 31],
    tnd_mix: Box<[f32; 203]>,
}

impl Apu {
    pub fn new(region: Region, sample_rate: f64) -> Self {
        let mut pulse_mix = [0.0; 31];
        for (i, m) in pulse_mix.iter_mut().enumerate().skip(1) {
            *m = 95.52 / (8128.0 / i as f32 + 100.0);
        }
        let mut tnd_mix = Box::new([0.0; 203]);
        for (i, m) in tnd_mix.iter_mut().enumerate().skip(1) {
            *m = 163.67 / (24329.0 / i as f32 + 100.0);
        }
        let mut a = Apu {
            pulse: Default::default(),
            triangle: Default::default(),
            noise: Default::default(),
            dmc: Default::default(),
            frame_irq: false,
            irq_inhibit: false,
            five_step: false,
            frame_cycle: 0,
            frame_step: 0,
            pending: 0,
            pending_delay: 0,
            block_tick: 0,
            settle: false,
            last_4017: 0,
            pal: false,
            mixed: 0,
            last_exp: 0.0,
            blip: Blip::new(region.timing().cpu_hz, sample_rate),
            pulse_mix,
            tnd_mix,
        };
        a.set_region(region);
        a.power_on();
        a
    }

    pub fn set_region(&mut self, r: Region) {
        // La Dendy garde les tables NTSC.
        self.pal = r == Region::Pal;
        self.blip.set_clock(r.timing().cpu_hz);
    }

    fn power_on(&mut self) {
        self.pulse = Default::default();
        self.pulse[1].second = true;
        self.triangle = Triangle { out: 15, ..Default::default() };
        self.noise = Noise { shift: 1, period: self.noise_period(0), ..Default::default() };
        self.dmc = Dmc { bits: 8, silent: true, start_addr: 0xC000, length: 1, ..Default::default() };
        self.dmc.period = self.dmc_period(0);
        // Parité du matériel : un rechargement arrête le processeur sur un cycle impair
        // et lui coûte donc quatre cycles.
        self.dmc.timer = self.dmc.period - 1;
        self.last_4017 = 0;
        self.restart_sequencer();
    }
    pub fn reset(&mut self) {
        self.write(0x4015, 0, false);
        self.frame_irq = false;
        self.dmc.irq = false;
        self.triangle.step = 0;
        self.dmc.out &= 1;
        self.restart_sequencer();
    }
    fn restart_sequencer(&mut self) {
        self.frame_irq = false;
        self.five_step = self.last_4017 & 0x80 != 0;
        self.irq_inhibit = self.last_4017 & 0x40 != 0;
        self.frame_cycle = 0;
        self.frame_step = 0;
        // Comme si $4017 venait d'être écrit juste avant la première instruction.
        self.pending = self.last_4017;
        self.pending_delay = 3;
        self.block_tick = 0;
    }

    fn noise_period(&self, i: u8) -> u16 {
        (if self.pal { NOISE_PAL } else { NOISE_NTSC })[(i & 15) as usize] - 1
    }
    fn dmc_period(&self, i: u8) -> u16 {
        (if self.pal { DMC_PAL } else { DMC_NTSC })[(i & 15) as usize] - 1
    }

    pub fn read_status(&mut self) -> u8 {
        let r = self.pulse[0].active() as u8
            | (self.pulse[1].active() as u8) << 1
            | ((self.triangle.length.count > 0) as u8) << 2
            | ((self.noise.length.count > 0) as u8) << 3
            | ((self.dmc.remaining > 0) as u8) << 4
            | (self.frame_irq as u8) << 6
            | (self.dmc.irq as u8) << 7;
        self.frame_irq = false;
        r
    }

    pub fn write(&mut self, addr: u16, v: u8, odd: bool) {
        self.settle = true;
        match addr {
            0x4000..=0x4007 => self.pulse[(addr >> 2 & 1) as usize].write(addr, v),
            0x4008 => {
                self.triangle.control = v & 0x80 != 0;
                self.triangle.length.new_halt = v & 0x80 != 0;
                self.triangle.linear_load = v & 0x7F;
            }
            0x400A => self.triangle.period = (self.triangle.period & 0x700) | v as u16,
            0x400B => {
                self.triangle.period = (self.triangle.period & 0xFF) | (v as u16 & 7) << 8;
                self.triangle.length.load(v);
                self.triangle.linear_reload = true;
            }
            0x400C => {
                self.noise.length.new_halt = v & 0x20 != 0;
                self.noise.env.write(v);
                self.noise.update();
            }
            0x400E => {
                self.noise.short = v & 0x80 != 0;
                self.noise.period = self.noise_period(v);
            }
            0x400F => {
                self.noise.length.load(v);
                self.noise.env.start = true;
            }
            0x4010 => {
                self.dmc.irq_on = v & 0x80 != 0;
                self.dmc.looping = v & 0x40 != 0;
                self.dmc.period = self.dmc_period(v);
                if !self.dmc.irq_on {
                    self.dmc.irq = false;
                }
            }
            0x4011 => self.dmc.out = v & 0x7F,
            0x4012 => self.dmc.start_addr = 0xC000 | (v as u16) << 6,
            0x4013 => self.dmc.length = (v as u16) << 4 | 1,
            0x4015 => {
                self.dmc.irq = false;
                self.pulse[0].enable(v & 1 != 0);
                self.pulse[1].enable(v & 2 != 0);
                self.triangle.length.enable(v & 4 != 0);
                self.noise.length.enable(v & 8 != 0);
                self.noise.update();
                self.dmc.set_enabled(v & 16 != 0, odd);
            }
            0x4017 => {
                self.last_4017 = v;
                self.pending = v;
                self.pending_delay = if odd { 4 } else { 3 };
                self.irq_inhibit = v & 0x40 != 0;
                if self.irq_inhibit {
                    self.frame_irq = false;
                }
            }
            _ => {}
        }
    }

    fn quarter(&mut self) {
        self.pulse[0].quarter();
        self.pulse[1].quarter();
        self.triangle.quarter();
        self.noise.env.tick(self.noise.length.halt);
        self.noise.update();
    }
    fn half(&mut self) {
        self.pulse[0].half();
        self.pulse[1].half();
        self.triangle.length.tick();
        self.noise.length.tick();
        self.noise.update();
    }

    #[inline]
    fn clock_sequencer(&mut self) {
        self.frame_cycle += 1;
        let table = if self.pal { &FRAME_PAL } else { &FRAME_NTSC }[self.five_step as usize];
        if self.frame_cycle >= table[self.frame_step as usize] {
            let step = self.frame_step;
            if !self.five_step && step >= 3 && !self.irq_inhibit {
                self.frame_irq = true;
            }
            if step != 3 && step != 5 && self.block_tick == 0 {
                self.quarter();
                if step == 1 || step == 4 {
                    self.half();
                }
                // Une écriture de $4017 juste après n'ajoute pas un second top.
                self.block_tick = 2;
            }
            self.frame_step += 1;
            if self.frame_step == 6 {
                self.frame_step = 0;
                self.frame_cycle = 0;
            }
        }
        if self.pending_delay > 0 {
            self.pending_delay -= 1;
            if self.pending_delay == 0 {
                self.five_step = self.pending & 0x80 != 0;
                self.frame_cycle = 0;
                self.frame_step = 0;
                if self.five_step && self.block_tick == 0 {
                    self.quarter();
                    self.half();
                    self.block_tick = 2;
                }
            }
        }
        if self.block_tick > 0 {
            self.block_tick -= 1;
        }
    }

    /// Un cycle processeur. `exp` est le niveau du son de la cartouche.
    #[inline]
    pub fn clock(&mut self, cycle: u64, exp: f32) {
        self.clock_sequencer();
        if self.settle {
            self.settle_lengths();
        }
        if cycle & 1 == 0 {
            self.pulse[0].clock();
            self.pulse[1].clock();
        }
        self.triangle.clock();
        self.noise.clock();
        self.dmc.clock();

        let key = u32::from_le_bytes([
            self.pulse[0].out + self.pulse[1].out,
            self.triangle.out,
            self.noise.out,
            self.dmc.out,
        ]);
        if key != self.mixed || exp != self.last_exp {
            self.mixed = key;
            self.last_exp = exp;
            let [p, t, n, d] = key.to_le_bytes();
            let v = self.pulse_mix[p as usize] + self.tnd_mix[3 * t as usize + 2 * n as usize + d as usize] + exp;
            self.blip.set_level(v);
        }
        self.blip.advance(1);
    }

    /// Rattrape les cycles `from + 1` à `to` en sautant ceux où aucun niveau ne change.
    pub fn run(&mut self, from: u64, to: u64) {
        let mut at = from;
        while at < to {
            let skip = self.idle_cycles(at).min((to - at) as u32);
            if skip > 0 {
                let even = ((at + skip as u64) / 2 - at / 2) as u32;
                self.pulse[0].skip(even);
                self.pulse[1].skip(even);
                self.triangle.skip(skip);
                self.noise.skip(skip);
                self.dmc.timer -= skip as u16;
                self.frame_cycle += skip;
                self.blip.advance(skip);
                at += skip as u64;
            } else {
                at += 1;
                self.clock(at, self.last_exp);
            }
        }
    }
    /// Nombre de cycles, après `at`, qui ne font que décompter.
    #[inline]
    fn idle_cycles(&self, at: u64) -> u32 {
        if self.settle
            || self.pending_delay | self.block_tick | self.dmc.start_delay | self.dmc.stop_delay != 0
        {
            return 0;
        }
        let table = if self.pal { &FRAME_PAL } else { &FRAME_NTSC }[self.five_step as usize];
        let mut n = (table[self.frame_step as usize]).saturating_sub(self.frame_cycle + 1);
        n = n.min(self.dmc.timer as u32);
        if !self.triangle.idle() {
            n = n.min(self.triangle.timer as u32);
        }
        if !self.noise.idle() {
            n = n.min(self.noise.timer as u32);
        }
        for p in &self.pulse {
            if !p.idle() {
                n = n.min(p.timer as u32 * 2 + (at & 1 == 0) as u32);
            }
        }
        n
    }
    /// Dans combien de cycles le son peut-il interrompre ou arrêter le processeur ?
    pub fn next_due(&self) -> u64 {
        if self.settle
            || self.pending_delay | self.block_tick | self.dmc.start_delay | self.dmc.stop_delay != 0
        {
            return 1;
        }
        let mut n = 20_000;
        if !self.five_step && !self.irq_inhibit {
            if self.frame_step > 3 {
                return 1;
            }
            let table = if self.pal { &FRAME_PAL } else { &FRAME_NTSC }[0];
            n = n.min(table[3].saturating_sub(self.frame_cycle).max(1));
        }
        if self.dmc.full && self.dmc.remaining > 0 {
            n = n.min(self.dmc.timer as u32 + 1 + (self.dmc.bits as u32 - 1) * (self.dmc.period as u32 + 1));
        }
        n as u64
    }
    fn settle_lengths(&mut self) {
        self.settle = false;
        self.pulse[0].settle();
        self.pulse[1].settle();
        self.triangle.length.settle();
        self.noise.length.settle();
        self.noise.update();
    }

    pub fn persist(&mut self, s: &mut State) {
        persist!(s; self.pulse, self.triangle, self.noise, self.dmc, self.frame_irq, self.irq_inhibit, self.five_step,
            self.frame_cycle, self.frame_step, self.pending, self.pending_delay, self.block_tick, self.settle,
            self.last_4017);
        let bad = self.frame_step > 5
            || self.triangle.step > 31
            || self.triangle.out > 15
            || self.dmc.out > 127
            || self.dmc.bits == 0
            || self.noise.out > 15
            || self.pulse.iter().any(|p| p.duty > 3 || p.step > 7 || p.out > 15);
        s.failed |= bad;
    }
}
