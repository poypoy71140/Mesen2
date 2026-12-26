//! Les consoles autres que la NES. Les moteurs viennent de jgenesis ; ce module leur
//! donne à tous la même forme : un jeu entre, des images et du son sortent.

mod region;

pub use region::{Region, from_name};

use genesis_config::{GenesisAspectRatio, GenesisButton, GenesisEmulatorConfig, GenesisInputs, GenesisRegion};
use genesis_core::GenesisEmulator;
use genesis_core::api::GenesisHardware;
use jgenesis_common::frontend::{
    AudioOutput, Color, EmulatorTrait, FrameSize, FrameTiming, InputPoller, MappableInputs, RenderFrameOptions,
    Renderer, SaveWriter, TickEffect, TimingMode,
};
use jgenesis_common::input::Player;
use smsgg_config::{GgAspectRatio, SmsAspectRatio, SmsGgButton, SmsGgInputs, SmsGgRegion, SmsModel};
use smsgg_core::{SmsGgEmulator, SmsGgEmulatorConfig, SmsGgHardware};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::num::NonZeroU32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum System {
    MasterSystem,
    GameGear,
    Sg1000,
    MegaDrive,
}

/// Boutons, un bit chacun. Les huit premiers sont ceux de la NES, dans le même ordre.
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
}

impl System {
    /// D'après l'extension, ou le contenu pour les `.bin`, que tout le monde utilise.
    pub fn of(name: &str, data: &[u8]) -> Option<System> {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        let sega = || data.get(0x100..0x110).is_some_and(|h| h.windows(4).any(|w| w == b"SEGA"));
        Some(match ext.as_str() {
            "sms" => System::MasterSystem,
            "gg" => System::GameGear,
            "sg" => System::Sg1000,
            "md" | "gen" | "smd" => System::MegaDrive,
            "bin" if sega() => System::MegaDrive,
            _ => return None,
        })
    }
}

/// Dernière image rendue par le moteur.
#[derive(Default)]
struct Screen {
    pixels: Vec<u32>,
    size: (usize, usize),
    /// Largeur d'un point divisée par sa hauteur, sur une télé de l'époque.
    ratio: f32,
}
impl Renderer for Screen {
    type Err = Infallible;
    fn render_frame(
        &mut self,
        buffer: &[Color],
        size: FrameSize,
        _: FrameTiming,
        options: RenderFrameOptions,
    ) -> Result<(), Infallible> {
        self.size = (size.width as usize, size.height as usize);
        self.ratio = options.pixel_aspect_ratio.map_or(1.0, f64::from) as f32;
        self.pixels.clear();
        let one = |c: &Color| 0xFF00_0000 | (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32;
        self.pixels.extend(buffer[..self.size.0 * self.size.1].iter().map(one));
        Ok(())
    }
}

/// Échantillons gauche puis droite.
#[derive(Default)]
struct Sound(Vec<f32>);
impl AudioOutput for Sound {
    type Err = Infallible;
    fn push_sample(&mut self, l: f64, r: f64) -> Result<(), Infallible> {
        self.0.extend([l as f32, r as f32]);
        Ok(())
    }
}

/// Mémoires à pile, par nom : « sav » pour la principale.
pub type Saves = BTreeMap<String, Vec<u8>>;

#[derive(Default)]
struct Battery(Saves);
impl SaveWriter for Battery {
    type Err = String;
    fn load_bytes(&mut self, extension: &str) -> Result<Vec<u8>, String> {
        self.0.get(extension).cloned().ok_or_else(|| "absent".into())
    }
    fn persist_bytes(&mut self, extension: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.insert(extension.into(), bytes.to_vec());
        Ok(())
    }
    fn load_serialized<D: bincode::Decode<()>>(&mut self, extension: &str) -> Result<D, String> {
        let data = self.load_bytes(extension)?;
        bincode::decode_from_slice(&data, bincode::config::standard()).map(|d| d.0).map_err(|e| e.to_string())
    }
    fn persist_serialized<E: bincode::Encode>(&mut self, extension: &str, data: E) -> Result<(), String> {
        let v = bincode::encode_to_vec(data, bincode::config::standard()).map_err(|e| e.to_string())?;
        self.persist_bytes(extension, &v)
    }
}

struct Hands<I>(I);
impl<I> InputPoller<I> for Hands<I> {
    fn poll(&mut self) -> &I {
        &self.0
    }
    fn set_rumble(&mut self, _: u16) {}
}

/// Tout ce qui sort d'une console pendant une image.
#[derive(Default)]
struct Out {
    screen: Screen,
    sound: Sound,
    battery: Battery,
}

/// Traduit nos boutons dans ceux de la console.
trait Buttons: EmulatorTrait {
    const MAP: &'static [(u32, Self::Button)];
}
impl Buttons for SmsGgEmulator {
    const MAP: &'static [(u32, SmsGgButton)] = &[
        (button::UP, SmsGgButton::Up),
        (button::DOWN, SmsGgButton::Down),
        (button::LEFT, SmsGgButton::Left),
        (button::RIGHT, SmsGgButton::Right),
        // Sur la manette, 1 est à gauche et 2 à droite, comme B et A.
        (button::B, SmsGgButton::Button1),
        (button::A, SmsGgButton::Button2),
        (button::START, SmsGgButton::Pause),
    ];
}
impl Buttons for GenesisEmulator {
    const MAP: &'static [(u32, GenesisButton)] = &[
        (button::UP, GenesisButton::Up),
        (button::DOWN, GenesisButton::Down),
        (button::LEFT, GenesisButton::Left),
        (button::RIGHT, GenesisButton::Right),
        (button::A, GenesisButton::A),
        (button::B, GenesisButton::B),
        (button::C, GenesisButton::C),
        (button::X, GenesisButton::X),
        (button::Y, GenesisButton::Y),
        (button::Z, GenesisButton::Z),
        (button::START, GenesisButton::Start),
        (button::SELECT, GenesisButton::Mode),
    ];
}

/// Aucune image ne demande autant de pas : au-delà, le moteur ne rendra plus la main.
const TOO_LONG: u32 = 20_000_000;

fn frame<E: Buttons>(emu: &mut E, mut inputs: E::Inputs, pads: &[u32], out: &mut Out) -> Result<(), String> {
    for (bits, player) in pads.iter().zip([Player::One, Player::Two]) {
        // Appuis seulement : la touche pause de la Master System est commune aux deux joueurs.
        for (_, b) in E::MAP.iter().filter(|m| bits & m.0 != 0) {
            inputs.set_field(*b, player, true);
        }
    }
    let mut hands = Hands(inputs);
    for _ in 0..TOO_LONG {
        match emu.tick(&mut out.screen, &mut out.sound, &mut hands, &mut out.battery) {
            Ok(TickEffect::None) => {}
            Ok(TickEffect::FrameRendered) => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("le jeu ne rend plus d'image".into())
}

/// Une partie ne se relit qu'avec le moteur qui l'a écrite.
fn head<E: EmulatorTrait>() -> Vec<u8> {
    format!("POYPOY jgenesis {}\n", E::save_state_version()).into_bytes()
}
fn encode<E: EmulatorTrait>(emu: &E) -> Vec<u8> {
    let mut out = head::<E>();
    out.extend(bincode::encode_to_vec(emu.to_save_state(), bincode::config::standard()).unwrap_or_default());
    out
}
fn decode<E: EmulatorTrait>(emu: &mut E, data: &[u8]) -> Result<(), String> {
    let body = data.strip_prefix(&head::<E>()[..]).ok_or("partie enregistrée par une autre version")?;
    let (state, _) = bincode::decode_from_slice(body, bincode::config::standard().with_limit::<{ 64 << 20 }>())
        .map_err(|_| "partie enregistrée abîmée")?;
    emu.load_state(state);
    Ok(())
}

enum Engine {
    Sega8(Box<SmsGgEmulator>),
    MegaDrive(Box<GenesisEmulator>),
}
macro_rules! each {
    ($engine:expr, $e:ident => $do:expr) => {
        match $engine {
            Engine::Sega8($e) => $do,
            Engine::MegaDrive($e) => $do,
        }
    };
}

const RATE: f64 = 48_000.0;

/// Une console allumée avec son jeu.
pub struct Machine {
    engine: Engine,
    pub system: System,
    out: Out,
    rate: u64,
    /// Ce qu'il faut pour rallumer la console.
    rom: Vec<u8>,
}

impl Machine {
    /// `region` : None pour laisser le moteur lire l'en-tête du jeu.
    pub fn new(system: System, rom: Vec<u8>, region: Option<Region>, saves: Saves) -> Result<Self, String> {
        let mut out = Out { battery: Battery(saves), ..Out::default() };
        let engine = start(system, &rom, region, &mut out)?;
        let mut m = Machine { engine, system, out, rate: 0, rom };
        m.set_rate(RATE);
        Ok(m)
    }

    /// Joue une image.
    pub fn run_frame(&mut self, pads: &[u32]) -> Result<(), String> {
        let out = &mut self.out;
        match &mut self.engine {
            Engine::Sega8(e) => frame(&mut **e, SmsGgInputs::default(), pads, out),
            Engine::MegaDrive(e) => frame(&mut **e, GenesisInputs::default(), pads, out),
        }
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
            each!(&mut self.engine, e => e.update_audio_output_frequency(hz));
        }
    }

    /// Vrai si la console tourne à la vitesse européenne.
    pub fn pal(&self) -> bool {
        match &self.engine {
            Engine::Sega8(e) => e.vdp_version().timing_mode() == TimingMode::Pal,
            Engine::MegaDrive(e) => e.timing_mode() == TimingMode::Pal,
        }
    }
    pub fn fps(&self) -> f64 {
        // Horloge de la console, 3420 battements par ligne.
        if self.pal() { 53_203_424.0 / 3420.0 / 313.0 } else { 53_693_175.0 / 3420.0 / 262.0 }
    }

    pub fn saves(&self) -> &Saves {
        &self.out.battery.0
    }
    pub fn save_state(&self) -> Vec<u8> {
        each!(&self.engine, e => encode(&**e))
    }
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        each!(&mut self.engine, e => decode(&mut **e, data))?;
        // La partie rechargée apporte son propre réglage du son.
        self.rate = 0;
        self.set_rate(RATE);
        let screen = &mut self.out.screen;
        let _ = each!(&mut self.engine, e => e.force_render(screen));
        Ok(())
    }
    /// Éteint et rallume la console ; la pile de la cartouche est gardée.
    pub fn restart(&mut self, region: Option<Region>) -> Result<(), String> {
        self.engine = start(self.system, &self.rom, region, &mut self.out)?;
        self.rate = 0;
        self.set_rate(RATE);
        Ok(())
    }
}

fn start(system: System, rom: &[u8], region: Option<Region>, out: &mut Out) -> Result<Engine, String> {
    let hardware = match system {
        System::MasterSystem => SmsGgHardware::MasterSystem,
        System::GameGear => SmsGgHardware::GameGear,
        System::Sg1000 => SmsGgHardware::Sg1000,
        System::MegaDrive => {
            // L'en-tête, et de quoi reconnaître un fichier entrelacé.
            if rom.len() < 0x200 {
                return Err("fichier de jeu trop court".into());
            }
            let mut rom = rom.to_vec();
            rom.resize(rom.len().max(0x4200), 0xFF);
            let forced_region = region.map(|r| match r {
                Region::Usa => GenesisRegion::NtscUs,
                Region::Japan => GenesisRegion::NtscJp,
                Region::Europe => GenesisRegion::Pal,
            });
            let config = GenesisEmulatorConfig {
                forced_region,
                // Les télés européennes écrasaient l'image ; les mêmes proportions partout sont plus belles.
                aspect_ratio: GenesisAspectRatio::Ntsc,
                ..GenesisEmulatorConfig::default()
            };
            let e = GenesisEmulator::create(GenesisHardware::Standalone, Some(rom), None, None, config, &mut out.battery)
                .map_err(|e| e.to_string())?;
            return Ok(Engine::MegaDrive(Box::new(e)));
        }
    };
    // Certains fichiers commencent par 512 octets ajoutés par les copieurs de l'époque.
    let rom = if rom.len() % 0x4000 == 512 { &rom[512..] } else { rom };
    let pal = region == Some(Region::Europe) && system != System::GameGear;
    let config = SmsGgEmulatorConfig {
        sms_timing_mode: if pal { TimingMode::Pal } else { TimingMode::Ntsc },
        sms_model: SmsModel::Sms2,
        forced_psg_version: None,
        sms_aspect_ratio: SmsAspectRatio::Ntsc,
        gg_aspect_ratio: GgAspectRatio::GgLcd,
        remove_sprite_limit: false,
        forced_region: region.map(|r| match r {
            Region::Japan => SmsGgRegion::Domestic,
            _ => SmsGgRegion::International,
        }),
        sms_crop_vertical_border: true,
        sms_crop_left_border: false,
        gg_frame_blending: false,
        gg_use_sms_resolution: false,
        psg_channels_enabled: [true; 4],
        fm_sound_unit_enabled: true,
        z80_divider: NonZeroU32::new(smsgg_config::NATIVE_Z80_DIVIDER).unwrap(),
        allow_opposing_joypad_directions: false,
        cheat_codes: Vec::new(),
    };
    Ok(Engine::Sega8(Box::new(SmsGgEmulator::create(Some(rom.to_vec()), None, hardware, config, &mut out.battery))))
}
