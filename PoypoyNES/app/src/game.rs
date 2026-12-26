//! Le jeu en cours, quelle que soit sa console : notre moteur NES, ou un de ceux de `consoles`.

use crate::roles::Layout;
use crate::video::Format;
use consoles::{Machine, System};
use nes_core::nes::Nes;
use nes_core::Region;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Console {
    /// NES, Famicom et lecteur de disquettes.
    Nes,
    Other(System),
}

/// Ordre de l'accueil.
pub const CONSOLES: [Console; 13] = [
    Console::Nes,
    Console::Other(System::MasterSystem),
    Console::Other(System::MegaDrive),
    Console::Other(System::MegaCd),
    Console::Other(System::Sega32X),
    Console::Other(System::GameGear),
    Console::Other(System::Sg1000),
    Console::Other(System::Snes),
    Console::Other(System::GameBoy),
    Console::Other(System::GameBoyColor),
    Console::Other(System::GameBoyAdvance),
    Console::Other(System::PcEngine),
    Console::Other(System::PcEngineCd),
];

impl Console {
    /// (nom, nom court, nom dans les fichiers de réglages)
    fn names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Console::Nes => ("NES / Famicom", "NES", "nes"),
            Console::Other(s) => match s {
                System::MasterSystem => ("Master System", "MS", "sms"),
                System::GameGear => ("Game Gear", "GG", "gg"),
                System::Sg1000 => ("SG-1000", "SG", "sg"),
                System::MegaDrive => ("Mega Drive", "MD", "md"),
                System::Sega32X => ("Mega Drive 32X", "32X", "32x"),
                System::MegaCd => ("Mega-CD", "MCD", "mcd"),
                System::Snes => ("Super Nintendo", "SNES", "snes"),
                System::GameBoy => ("Game Boy", "GB", "gb"),
                System::GameBoyColor => ("Game Boy Color", "GBC", "gbc"),
                System::GameBoyAdvance => ("Game Boy Advance", "GBA", "gba"),
                System::PcEngine => ("PC Engine", "PCE", "pce"),
                System::PcEngineCd => ("PC Engine CD", "PCE CD", "pcecd"),
            },
        }
    }
    pub fn name(self) -> &'static str {
        self.names().0
    }
    pub fn tag(self) -> &'static str {
        self.names().1
    }
    pub fn key(self) -> &'static str {
        self.names().2
    }
    pub fn from_key(k: &str) -> Option<Console> {
        CONSOLES.into_iter().find(|c| c.key() == k)
    }
    /// Listes de jeux et de jaquettes du projet libretro.
    pub fn lists(self) -> &'static [&'static str] {
        match self {
            Console::Nes => &["Nintendo - Nintendo Entertainment System", "Nintendo - Family Computer Disk System"],
            Console::Other(s) => match s {
                System::MasterSystem => &["Sega - Master System - Mark III"],
                System::GameGear => &["Sega - Game Gear"],
                System::Sg1000 => &["Sega - SG-1000"],
                System::MegaDrive => &["Sega - Mega Drive - Genesis"],
                System::Sega32X => &["Sega - 32X"],
                System::MegaCd => &["Sega - Mega-CD - Sega CD"],
                System::Snes => &["Nintendo - Super Nintendo Entertainment System"],
                System::GameBoy => &["Nintendo - Game Boy"],
                System::GameBoyColor => &["Nintendo - Game Boy Color"],
                System::GameBoyAdvance => &["Nintendo - Game Boy Advance"],
                System::PcEngine => &["NEC - PC Engine - TurboGrafx 16"],
                System::PcEngineCd => &["NEC - PC Engine CD - TurboGrafx-CD"],
            },
        }
    }
    pub fn layout(self) -> Layout {
        match self {
            Console::Other(System::MegaDrive | System::Sega32X | System::MegaCd) => Layout::MegaDrive,
            Console::Other(System::Snes) => Layout::Snes,
            Console::Other(System::GameBoyAdvance) => Layout::Advance,
            _ => Layout::Two,
        }
    }
    /// Vrai si la console existait en 50 et en 60 Hz. Pour un CD de Mega-CD, le pays du BIOS
    /// doit être celui du disque : il n'y a pas de choix.
    pub fn two_speeds(self) -> bool {
        use System::*;
        !matches!(self, Console::Other(GameGear | MegaCd | GameBoy | GameBoyColor | GameBoyAdvance | PcEngine | PcEngineCd))
    }
}

pub enum Game {
    Nes(Box<Nes>),
    Other(Box<Machine>),
}

impl Game {
    pub fn nes(&self) -> Option<&Nes> {
        if let Game::Nes(n) = self { Some(n) } else { None }
    }
    pub fn nes_mut(&mut self) -> Option<&mut Nes> {
        if let Game::Nes(n) = self { Some(n) } else { None }
    }
    pub fn fps(&self) -> f64 {
        match self {
            Game::Nes(n) => n.region.fps(),
            Game::Other(m) => m.fps(),
        }
    }
    /// Vitesse américaine et japonaise, ou européenne.
    pub fn region(&self) -> Region {
        match self {
            Game::Nes(n) => n.region,
            Game::Other(m) => if m.pal() { Region::Pal } else { Region::Ntsc },
        }
    }
    pub fn format(&self) -> Format {
        match self {
            Game::Nes(_) => Format::NES,
            Game::Other(m) => Format { w: m.size().0, h: m.size().1, shape: m.shape() },
        }
    }
    /// Image en cours, en 0xFFRRGGBB.
    pub fn pixels(&self, palette: &[u32; 512]) -> Vec<u32> {
        match self {
            Game::Nes(n) => n.frame().iter().map(|p| palette[*p as usize] | 0xFF00_0000).collect(),
            Game::Other(m) => m.pixels().to_vec(),
        }
    }
    /// `speed` : vitesse du jeu par rapport à la console, pour que le son suive l'image.
    pub fn set_speed(&mut self, speed: f64) {
        match self {
            Game::Nes(n) => n.apu.blip.set_speed(speed),
            Game::Other(m) => m.set_rate(crate::RATE as f64 / speed),
        }
    }
    /// Joue une image ; le son, gauche puis droite, est ajouté à `sound`.
    pub fn run_frame(&mut self, pads: &[u32], sound: &mut Vec<f32>) -> Result<(), String> {
        match self {
            Game::Nes(n) => {
                n.run_frame();
                // La NES n'a qu'une voie : la même dans les deux oreilles.
                let mut one = Vec::with_capacity(1024);
                n.apu.blip.read(&mut one);
                sound.extend(one.iter().flat_map(|v| [*v, *v]));
            }
            Game::Other(m) => {
                m.run_frame(&pads[..m.system().players()])?;
                m.read_sound(sound);
            }
        }
        Ok(())
    }
    /// Images où le jeu n'a pas fini à temps ; mesuré sur la NES seulement.
    pub fn lag(&self) -> Option<u64> {
        self.nes().map(|n| n.lag_frames)
    }
    pub fn save_state(&mut self) -> Vec<u8> {
        match self {
            Game::Nes(n) => n.save_state(),
            Game::Other(m) => m.save_state(),
        }
    }
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        match self {
            Game::Nes(n) => n.load_state(data).map_err(str::to_string),
            Game::Other(m) => m.load_state(data),
        }
    }
}
