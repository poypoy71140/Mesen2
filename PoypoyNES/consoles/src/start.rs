//! Allumer chaque console avec son jeu.

use crate::engine::{Engine, Running};
use crate::screen::Out;
use crate::system::{Firmware, System};
use crate::{Media, Region};
use cdrom::reader::{CdRom, CdRomFileFormat};
use gb_core::api::{BootRoms, GameBoyEmulator, GameBoyEmulatorConfig};
use gb_config::{GbAspectRatio, GbAudioResampler, GbPalette};
use gba_core::api::{GameBoyAdvanceEmulator, GbaEmulatorConfig};
use genesis_config::{GenesisAspectRatio, GenesisEmulatorConfig, GenesisInputs, GenesisRegion};
use genesis_core::GenesisEmulator;
use genesis_core::api::GenesisHardware;
use jgenesis_common::frontend::{ColorCorrection, FiniteF32, TimingMode};
use pce_config::{PceGamepadType, PceRegion};
use pce_core::api::{PcEngineEmulator, PceEmulatorConfig};
use smsgg_config::{GgAspectRatio, SmsAspectRatio, SmsGgRegion, SmsModel};
use smsgg_core::{SmsGgEmulator, SmsGgEmulatorConfig, SmsGgHardware};
use snes_core::api::{CoprocessorRoms, SnesEmulator, SnesEmulatorConfig, SnesLoadError};
use snes_core::input::{SnesController, SnesInputs};
use std::num::{NonZeroU32, NonZeroU64};

/// BIOS libre de Game Boy Advance (DenSinH et fleroviux, licence MIT), quand le joueur n'a pas l'original.
const FREE_GBA_BIOS: &[u8] = include_bytes!("../assets/gba-bios-libre.bin");

type Started = Result<Box<dyn Engine>, String>;

pub fn start(m: &Media, region: Option<Region>, out: &mut Out) -> Started {
    match m.system {
        System::MasterSystem | System::GameGear | System::Sg1000 => sega8(m, region, out),
        System::MegaDrive | System::Sega32X | System::MegaCd => mega_drive(m, region, out),
        System::Snes => snes(m, region, out),
        System::GameBoy | System::GameBoyColor => game_boy(m, out),
        System::GameBoyAdvance => advance(m, out),
        System::PcEngine | System::PcEngineCd => pc_engine(m, region, out),
    }
}

fn missing(f: Firmware) -> String {
    format!("il manque le fichier {}, à mettre dans le dossier BIOS", f.names()[0])
}
fn open_disc(m: &Media) -> Result<Option<CdRom>, String> {
    let Some(path) = &m.disc else { return Ok(None) };
    let format = CdRomFileFormat::from_file_path(path).ok_or("format de CD inconnu")?;
    CdRom::open(path, format).map(Some).map_err(|e| format!("CD illisible : {e}"))
}

fn sega8(m: &Media, region: Option<Region>, out: &mut Out) -> Started {
    let hardware = match m.system {
        System::GameGear => SmsGgHardware::GameGear,
        System::Sg1000 => SmsGgHardware::Sg1000,
        _ => SmsGgHardware::MasterSystem,
    };
    // Certains fichiers commencent par 512 octets ajoutés par les copieurs de l'époque.
    let rom = if m.rom.len() % 0x4000 == 512 { &m.rom[512..] } else { &m.rom };
    let pal = region == Some(Region::Europe) && m.system != System::GameGear;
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
    let emu = SmsGgEmulator::create(Some(rom.to_vec()), None, hardware, config, &mut out.battery);
    Ok(Box::new(Running { emu, idle: Default::default() }))
}

fn mega_drive(m: &Media, region: Option<Region>, out: &mut Out) -> Started {
    let mut disc = open_disc(m)?;
    let mut region = region.map(|r| match r {
        Region::Usa => GenesisRegion::NtscUs,
        Region::Japan => GenesisRegion::NtscJp,
        Region::Europe => GenesisRegion::Pal,
    });
    let (mut rom, mut bios) = (None, None);
    let hardware = match m.system {
        System::MegaCd => {
            // Le BIOS doit être du même pays que le jeu, sinon le jeu refuse de démarrer.
            if region.is_none() {
                region = disc.as_mut().and_then(|d| segacd_core::api::parse_disc_region(d).ok());
            }
            let f = match region {
                Some(GenesisRegion::Pal) => Firmware::MegaCdEurope,
                Some(GenesisRegion::NtscJp) => Firmware::MegaCdJapan,
                _ => Firmware::MegaCdUsa,
            };
            bios = Some((m.firmware)(f).ok_or_else(|| missing(f))?);
            GenesisHardware::SegaCd
        }
        s => {
            if m.rom.len() < 0x200 {
                return Err("fichier de jeu trop court".into());
            }
            let mut r = m.rom.clone();
            // De quoi chercher les traces d'un fichier entrelacé.
            r.resize(r.len().max(0x4200), 0xFF);
            rom = Some(r);
            if s == System::Sega32X { GenesisHardware::Sega32X } else { GenesisHardware::Standalone }
        }
    };
    let config = GenesisEmulatorConfig {
        forced_region: region,
        // Les télés européennes écrasaient l'image ; les mêmes proportions partout sont plus belles.
        aspect_ratio: GenesisAspectRatio::Ntsc,
        ..GenesisEmulatorConfig::default()
    };
    let emu = GenesisEmulator::create(hardware, rom, bios, disc, config, &mut out.battery).map_err(|e| e.to_string())?;
    Ok(Box::new(Running { emu, idle: GenesisInputs::default() }))
}

fn snes(m: &Media, region: Option<Region>, out: &mut Out) -> Started {
    let config = SnesEmulatorConfig {
        forced_timing_mode: region.map(|r| if r == Region::Europe { TimingMode::Pal } else { TimingMode::Ntsc }),
        ..SnesEmulatorConfig::default()
    };
    let chip = |name: &'static str| {
        let data = (m.firmware)(Firmware::SnesChip(name))?;
        let read: Box<dyn Fn() -> Result<Vec<u8>, (std::io::Error, String)> + Send + Sync> = Box::new(move || Ok(data.clone()));
        Some(read)
    };
    let chips = CoprocessorRoms {
        dsp1: chip("dsp1"),
        dsp2: chip("dsp2"),
        dsp3: chip("dsp3"),
        dsp4: chip("dsp4"),
        st010: chip("st010"),
        st011: chip("st011"),
        st018: chip("st018"),
    };
    let emu = SnesEmulator::create(m.rom.clone(), config, chips, &mut out.battery).map_err(|e| {
        let name = match e {
            SnesLoadError::MissingDsp1Rom => "dsp1",
            SnesLoadError::MissingDsp2Rom => "dsp2",
            SnesLoadError::MissingDsp3Rom => "dsp3",
            SnesLoadError::MissingDsp4Rom => "dsp4",
            SnesLoadError::MissingSt010Rom => "st010",
            SnesLoadError::MissingSt011Rom => "st011",
            SnesLoadError::MissingSt018Rom => "st018",
            e => return e.to_string(),
        };
        format!("ce jeu a une puce spéciale, {}", missing(Firmware::SnesChip(name)))
    })?;
    let idle = SnesInputs { p2: SnesController::Gamepad(Default::default()), ..SnesInputs::default() };
    Ok(Box::new(Running { emu, idle }))
}

fn lcd(gamma: f32) -> FiniteF32 {
    FiniteF32::try_from(gamma).unwrap()
}

fn game_boy(m: &Media, out: &mut Out) -> Started {
    let config = GameBoyEmulatorConfig {
        force_dmg_mode: false,
        force_cgb_mode: false,
        pretend_to_be_gba: false,
        aspect_ratio: GbAspectRatio::SquarePixels,
        gb_palette: GbPalette::GreenTint,
        gb_custom_palette: [(0, 0, 0); 4],
        gbc_color_correction: ColorCorrection::GbcLcd { screen_gamma: lcd(2.0) },
        frame_blending: true,
        audio_resampler: GbAudioResampler::default(),
        allow_opposing_joypad_directions: false,
    };
    let boot = BootRoms { dmg: None, cgb: None };
    let emu = GameBoyEmulator::create(m.rom.clone(), boot, config, &mut out.battery).map_err(|e| e.to_string())?;
    Ok(Box::new(Running { emu, idle: Default::default() }))
}

fn advance(m: &Media, out: &mut Out) -> Started {
    let own = (m.firmware)(Firmware::GameBoyAdvance);
    let config = GbaEmulatorConfig {
        skip_bios_animation: own.is_none(),
        color_correction: ColorCorrection::GbaLcd { screen_gamma: lcd(3.2) },
        frame_blending: true,
        ..GbaEmulatorConfig::default()
    };
    let bios = own.unwrap_or_else(|| FREE_GBA_BIOS.to_vec());
    let emu = GameBoyAdvanceEmulator::create(m.rom.clone(), bios, config, &mut out.battery).map_err(|e| e.to_string())?;
    Ok(Box::new(Running { emu, idle: Default::default() }))
}

fn pc_engine(m: &Media, region: Option<Region>, out: &mut Out) -> Started {
    let disc = open_disc(m)?;
    let rom = if disc.is_some() {
        (m.firmware)(Firmware::PcEngineCard).ok_or_else(|| missing(Firmware::PcEngineCard))?
    } else {
        m.rom.clone()
    };
    let rom = if rom.len() % 0x2000 == 512 { rom[512..].to_vec() } else { rom };
    let config = PceEmulatorConfig {
        load_disc_into_ram: false,
        always_emulate_cd_rom: false,
        // Les jeux américains vérifient la console ; les japonais, non.
        region: if region == Some(Region::Japan) { PceRegion::PcEngine } else { PceRegion::TurboGrafx16 },
        system_card_model: Default::default(),
        cpu_fast_clock_divider: NonZeroU64::new(pce_config::NATIVE_FAST_CPU_DIVIDER).unwrap(),
        aspect_ratio: Default::default(),
        palette: Default::default(),
        crop_overscan: true,
        remove_sprite_limits: false,
        quantize_adpcm_output: true,
        psg_audio_resampler: Default::default(),
        psg_channels_enabled: [true; 6],
        psg_enabled: true,
        cd_da_enabled: true,
        adpcm_enabled: true,
        psg_volume_adjustment_db: 0.0,
        cd_da_volume_adjustment_db: 0.0,
        adpcm_volume_adjustment_db: 0.0,
        // Deux manettes, par la prise multiple.
        input_device: pce_config::PceInputDevice::TurboTap,
        turbo_tap_connected: [true, true, false, false, false],
        turbo_tap_gamepad_types: [PceGamepadType::TwoButton; 5],
        allow_opposing_joypad_directions: false,
        allow_simultaneous_run_select: true,
    };
    let emu = PcEngineEmulator::create(rom, disc, config, &mut out.battery);
    Ok(Box::new(Running { emu, idle: Default::default() }))
}
