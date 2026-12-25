//! Cadence du jeu. La vitesse vient toujours de l'horloge du PC, jamais de l'écran :
//! un écran à 60, 75 ou 144 Hz donne la même vitesse de jeu et le même son.
//!
//! Quand l'écran bat presque au rythme de la console (à 1 % près, ou à un multiple),
//! on montre exactement une image par battement : le défilement est parfaitement
//! régulier, et le son est recalé de la même fraction, inaudible.

const TOLERANCE: f64 = 0.01;

pub struct Pacer {
    fps: f64,
    /// Fréquence annoncée par le système, point de départ de la mesure.
    reported: f64,
    /// Durée mesurée d'un battement de l'écran, en secondes.
    period: f64,
    /// Écart entre l'affichage et les battements attendus.
    phase: f64,
    /// Images dues mais pas encore jouées.
    owed: f64,
    beat: u32,
    /// Images rattrapées en double parce que le PC était en retard.
    pub late: u32,
}

impl Pacer {
    pub fn new(fps: f64, refresh: f64) -> Self {
        let mut p = Pacer { fps, reported: 0.0, period: 0.0, phase: 0.0, owed: 0.0, beat: 0, late: 0 };
        p.set_refresh(refresh);
        p
    }
    /// À rappeler quand la fenêtre change d'écran ; sans effet si rien n'a changé.
    pub fn set_refresh(&mut self, hz: f64) {
        let hz = if hz > 20.0 { hz } else { 60.0 };
        if hz != self.reported {
            self.reported = hz;
            self.period = 1.0 / hz;
            self.phase = 0.0;
        }
    }
    pub fn set_fps(&mut self, fps: f64) {
        self.fps = fps;
        self.owed = 0.0;
    }
    pub fn refresh(&self) -> f64 {
        1.0 / self.period
    }
    /// Nombre de battements d'écran par image quand les deux rythmes s'accordent.
    pub fn locked(&self) -> Option<u32> {
        (1..=6).find(|k| ((self.refresh() / *k as f64) / self.fps - 1.0).abs() < TOLERANCE)
    }
    /// Vitesse réelle par rapport à la console ; le son est produit en conséquence.
    pub fn speed(&self) -> f64 {
        self.locked().map_or(1.0, |k| self.refresh() / k as f64 / self.fps)
    }
    /// Suit les battements de l'écran, même quand un affichage arrive en retard ou en avance.
    fn measure(&mut self, dt: f64) {
        self.phase += dt;
        let beats = (self.phase / self.period).round();
        self.phase -= beats * self.period;
        if beats > 4.0 {
            self.phase = 0.0;
        } else if beats > 0.0 {
            let range = 0.97 / self.reported..1.03 / self.reported;
            self.period = (self.period + self.phase * 0.003).clamp(range.start, range.end);
            self.phase *= 0.9;
        }
    }
    /// `dt` secondes se sont écoulées depuis le dernier affichage : combien d'images jouer ?
    pub fn frames(&mut self, dt: f64) -> u32 {
        self.measure(dt);
        self.owed += dt * self.fps * self.speed();
        let mut n;
        if let Some(k) = self.locked() {
            self.beat += 1;
            n = (self.beat >= k) as u32;
            if n > 0 {
                self.beat = 0;
            }
            if self.owed - n as f64 > 1.5 {
                n += 1;
                self.late += 1;
            } else if n > 0 && self.owed - (n as f64) < -1.5 {
                n = 0;
            }
            self.owed -= n as f64;
            // Oublie peu à peu les petites erreurs de mesure, au fil du temps écoulé.
            self.owed *= (1.0 - dt * self.fps * 0.004).clamp(0.0, 1.0);
        } else {
            n = self.owed.max(0.0) as u32;
            self.owed -= n as f64;
            if n > 1 && self.refresh() > self.fps {
                self.late += n - 1;
            }
        }
        // Après un long arrêt (fenêtre déplacée, mise en veille), on ne rattrape pas tout.
        if self.owed > 3.0 || n > 4 {
            self.owed = 0.0;
            n = n.min(4);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NTSC: f64 = 60.0988;
    const PAL: f64 = 50.007;

    /// Joue `secs` secondes sur un écran donné ; rend (images par seconde, plus grand
    /// écart entre deux images, plus petit écart), en battements d'écran.
    fn simulate(fps: f64, reported: f64, real: f64, secs: f64) -> (f64, u32, u32) {
        let mut p = Pacer::new(fps, reported);
        let beats = (secs * real) as u32;
        let (mut total, mut gap, mut max, mut min) = (0, 0, 0, u32::MAX);
        for i in 0..beats {
            // Un peu d'irrégularité, comme sur un vrai PC.
            let dt = 1.0 / real + [0.0003, -0.0002, 0.0001, -0.0002][i as usize & 3];
            let n = p.frames(dt);
            gap += 1;
            if i > beats / 2 {
                total += n;
                if n > 0 {
                    max = max.max(gap);
                    min = min.min(gap);
                }
            }
            if n > 0 {
                gap = 0;
            }
        }
        (total as f64 / (secs / 2.0), max, min)
    }

    #[test]
    fn vitesse_juste_sur_tous_les_ecrans() {
        for fps in [NTSC, PAL] {
            for real in [50.0, 59.94, 60.0, 72.0, 75.0, 100.0, 119.88, 120.0, 143.9, 144.0, 165.0, 240.0] {
                let (got, ..) = simulate(fps, f64::round(real), real, 60.0);
                assert!((got / fps - 1.0).abs() < 0.004, "{fps} sur {real} Hz : {got}");
            }
        }
    }
    #[test]
    fn defilement_regulier_quand_les_rythmes_s_accordent() {
        for (fps, reported, real, k) in
            [(NTSC, 60.0, 60.0, 1), (NTSC, 59.0, 59.94, 1), (NTSC, 120.0, 119.88, 2), (PAL, 50.0, 50.0, 1), (PAL, 100.0, 100.0, 2)]
        {
            let (_, max, min) = simulate(fps, reported, real, 60.0);
            assert_eq!((max, min), (k, k), "{fps} sur {real} Hz");
        }
    }
    #[test]
    fn affichages_irreguliers() {
        // Un écran à 61,6 Hz annoncé à 60, avec des affichages qui se chevauchent.
        let mut p = Pacer::new(NTSC, 60.0);
        let beat = 1.0 / 61.6;
        let mut n = 0;
        for i in 0..12_000 {
            let k = p.frames(beat * [1.7, 0.3, 1.1, 0.9][i & 3]);
            n += if i >= 6_000 { k } else { 0 };
        }
        let got = n as f64 / (6_000.0 * beat);
        assert!((got / NTSC - 1.0).abs() < 0.007, "{got}");
    }
    #[test]
    fn sans_synchronisation_la_vitesse_reste_juste() {
        // L'affichage n'attend pas l'écran : 2000 passages par seconde.
        let mut p = Pacer::new(NTSC, 60.0);
        let n: u32 = (0..20_000).map(|_| p.frames(0.0005)).sum();
        assert!((n as f64 / 10.0 / NTSC - 1.0).abs() < 0.02, "{n}");
    }
}
