//! Les consoles autres que la NES. Les moteurs viennent de jgenesis ; ce module leur
//! donne à tous la même forme : un jeu entre, des images et du son sortent.

mod engine;
mod region;
mod screen;
mod start;
mod system;

pub use region::{Region, from_name};
pub use screen::Saves;
pub use system::{Firmware, HEAD, System};

use engine::Engine;
use screen::{Battery, Out};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

/// Boutons, un bit chacun. Les huit premiers sont ceux de la NES, dans le même ordre.
/// Les bits 8 à 15 restent libres pour l'application.
pub mod button {
    pub const A: u32 = 1;
    pub const B: u32 = 1 << 1;
    pub const SELECT: u32 = 1 << 2;
    pub const START: u32 = 1 << 3;
    pub const UP: u32 = 1 << 4;
    pub const DOWN: u32 = 1 << 5;
    pub const LEFT: u32 = 1 << 6;
    pub const RIGHT: u32 = 1 << 7;
    pub const C: u32 = 1 << 16;
    pub const X: u32 = 1 << 17;
    pub const Y: u32 = 1 << 18;
    pub const Z: u32 = 1 << 19;
    pub const L: u32 = 1 << 20;
    pub const R: u32 = 1 << 21;
}

/// Cherche un fichier de constructeur chez le joueur.
pub type Find = Box<dyn Fn(Firmware) -> Option<Vec<u8>>>;

/// Ce qu'on met dans la console.
pub struct Media {
    pub system: System,
    /// Cartouche ; vide pour un CD.
    pub rom: Vec<u8>,
    pub disc: Option<PathBuf>,
    pub firmware: Find,
}

/// Un fichier de jeu abîmé peut faire planter un moteur : c'est alors une erreur comme une autre.
pub(crate) fn guard<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| "le moteur s'est arrêté sur une erreur".to_string())
}

const RATE: f64 = 48_000.0;

/// Une console allumée avec son jeu.
pub struct Machine {
    engine: Box<dyn Engine>,
    media: Media,
    out: Out,
    rate: u64,
    /// Temps de jeu dû et pas encore joué, en secondes.
    owed: f64,
}

impl Machine {
    /// `region` : None pour laisser le moteur lire l'en-tête du jeu.
    pub fn new(media: Media, region: Option<Region>, saves: Saves) -> Result<Self, String> {
        let mut out = Out { battery: Battery(saves), ..Out::default() };
        let engine = guard(|| start::start(&media, region, &mut out))??;
        let mut m = Machine { engine, media, out, rate: 0, owed: 0.0 };
        m.ready();
        Ok(m)
    }
    fn ready(&mut self) {
        self.rate = 0;
        self.owed = 0.0;
        self.set_rate(RATE);
        // Donne tout de suite la taille et la cadence.
        self.engine.show(&mut self.out);
    }
    pub fn system(&self) -> System {
        self.media.system
    }

    /// Joue la durée d'une image. Après une erreur, il ne faut plus rien demander au jeu que `restart`.
    pub fn run_frame(&mut self, pads: &[u32]) -> Result<(), String> {
        let (engine, out) = (&mut self.engine, &mut self.out);
        let period = 1.0 / out.screen.fps;
        self.owed += period;
        let (before, start) = (out.sound.0.len(), self.owed);
        while self.owed > period * 0.25 {
            guard(|| engine.frame(pads, out))??;
            self.owed -= out.screen.lasted.max(period * 0.1);
        }
        // Une Game Boy dont le son est éteint donne deux fois moins d'échantillons : le reste est du silence.
        let (got, want) = (out.sound.0.len() - before, 2 * ((start - self.owed) * self.rate as f64) as usize);
        if got * 10 < want * 9 {
            let quiet = out.sound.0.last_chunk::<2>().copied().unwrap_or_default();
            out.sound.0.extend(quiet.iter().cycle().take(want - got));
        }
        Ok(())
    }

    /// Dernière image, en 0xFFRRGGBB.
    pub fn pixels(&self) -> &[u32] {
        &self.out.screen.pixels
    }
    pub fn size(&self) -> (usize, usize) {
        self.out.screen.size
    }
    /// Largeur sur hauteur de l'image entière, telle qu'une télé la montrait.
    pub fn shape(&self) -> f32 {
        let (w, h) = self.size();
        if h == 0 { 4.0 / 3.0 } else { w as f32 * self.out.screen.ratio / h as f32 }
    }

    /// Prend le son joué depuis la dernière fois, gauche puis droite.
    pub fn read_sound(&mut self, to: &mut Vec<f32>) {
        to.append(&mut self.out.sound.0);
    }
    /// Échantillons par seconde de jeu : un peu plus ou un peu moins cale le son sur l'écran.
    pub fn set_rate(&mut self, hz: f64) {
        let hz = hz.round() as u64;
        if hz != self.rate {
            self.rate = hz;
            self.engine.set_rate(hz);
        }
    }

    pub fn fps(&self) -> f64 {
        self.out.screen.fps
    }
    /// Vrai si la console tourne à la vitesse européenne.
    pub fn pal(&self) -> bool {
        self.fps() < 55.0
    }

    pub fn saves(&self) -> &Saves {
        &self.out.battery.0
    }
    pub fn save_state(&self) -> Vec<u8> {
        self.engine.save()
    }
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let engine = &mut self.engine;
        guard(|| engine.load(data))??;
        // La partie rechargée apporte son propre réglage du son.
        self.ready();
        Ok(())
    }
    /// Éteint et rallume la console ; la pile de la cartouche est gardée.
    pub fn restart(&mut self, region: Option<Region>) -> Result<(), String> {
        let (media, out) = (&self.media, &mut self.out);
        self.engine = guard(|| start::start(media, region, out))??;
        self.ready();
        Ok(())
    }
}
