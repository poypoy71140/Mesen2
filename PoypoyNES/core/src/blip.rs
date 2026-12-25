//! Synthèse à bande limitée : chaque changement de niveau est déposé à sa place
//! exacte, entre deux échantillons, ce qui supprime les sifflements parasites.
//! Le pas est réglable en continu pour caler le son sur la carte son du PC.

const PHASES: usize = 64;
const TAPS: usize = 24;
const CAPACITY: usize = 1 << 14;

pub struct Blip {
    kernel: Vec<[f32; TAPS]>,
    buf: Vec<f32>,
    pos: f64,
    step: f64,
    clock_hz: f64,
    sample_rate: f64,
    speed: f64,
    level: f32,
    acc: f32,
    hp_in: f32,
    hp_out: f32,
    lp: f32,
    hp_k: f32,
    lp_k: f32,
}

impl Blip {
    pub fn new(clock_hz: f64, sample_rate: f64) -> Self {
        use std::f64::consts::PI;
        let mut kernel = Vec::with_capacity(PHASES);
        for p in 0..PHASES {
            let mut k = [0f64; TAPS];
            for (i, v) in k.iter_mut().enumerate() {
                let x = i as f64 - (TAPS / 2 - 1) as f64 - (p as f64 + 0.5) / PHASES as f64;
                let cutoff = 0.90;
                let sinc = if x.abs() < 1e-9 { cutoff } else { (PI * x * cutoff).sin() / (PI * x) };
                let w = x / (TAPS as f64 / 2.0);
                let window = if w.abs() < 1.0 { 0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos() } else { 0.0 };
                *v = sinc * window;
            }
            let sum: f64 = k.iter().sum();
            let mut out = [0f32; TAPS];
            for (o, v) in out.iter_mut().zip(k) {
                *o = (v / sum) as f32;
            }
            kernel.push(out);
        }
        let mut b = Blip {
            kernel,
            buf: vec![0.0; CAPACITY + TAPS],
            pos: 0.0,
            step: 0.0,
            clock_hz,
            sample_rate,
            speed: 1.0,
            level: 0.0,
            acc: 0.0,
            hp_in: 0.0,
            hp_out: 0.0,
            lp: 0.0,
            hp_k: (-2.0 * PI * 37.0 / sample_rate).exp() as f32,
            lp_k: (1.0 - (-2.0 * PI * 14_000.0 / sample_rate).exp()) as f32,
        };
        b.update();
        b
    }
    fn update(&mut self) {
        self.step = self.sample_rate / (self.clock_hz * self.speed);
    }
    pub fn set_clock(&mut self, hz: f64) {
        self.clock_hz = hz;
        self.update();
    }
    /// Vitesse réelle du jeu par rapport à la console (1,0 = identique).
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        self.update();
    }
    #[inline]
    pub fn set_level(&mut self, v: f32) {
        let d = v - self.level;
        self.level = v;
        let i = self.pos as usize;
        let k = &self.kernel[((self.pos - i as f64) * PHASES as f64) as usize & (PHASES - 1)];
        for (b, k) in self.buf[i..i + TAPS].iter_mut().zip(k) {
            *b += d * k;
        }
    }
    #[inline(always)]
    pub fn advance(&mut self, cycles: u32) {
        self.pos += self.step * cycles as f64;
        if self.pos >= (CAPACITY / 2) as f64 {
            // Personne ne lit le son : on repart sans déborder.
            self.drain(|_| {});
        }
    }
    #[cold]
    fn drain(&mut self, mut f: impl FnMut(f32)) {
        let n = self.pos as usize;
        for i in 0..n {
            self.acc += self.buf[i];
            let hp = self.hp_k * (self.hp_out + self.acc - self.hp_in);
            self.hp_in = self.acc;
            self.hp_out = hp;
            self.lp += self.lp_k * (hp - self.lp);
            f(self.lp);
        }
        self.buf.copy_within(n..n + TAPS, 0);
        self.buf[TAPS..n + TAPS].fill(0.0);
        self.pos -= n as f64;
    }
    /// Ajoute à `out` les échantillons terminés.
    pub fn read(&mut self, out: &mut Vec<f32>) {
        self.drain(|s| out.push(s));
    }
}
