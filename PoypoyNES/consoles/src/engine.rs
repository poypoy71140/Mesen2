//! Même forme pour tous les moteurs : une image à la fois, avec nos boutons.

use crate::button;
use crate::screen::Out;
use gb_config::GameBoyButton;
use gb_core::api::GameBoyEmulator;
use gba_config::GbaButton;
use gba_core::api::GameBoyAdvanceEmulator;
use genesis_config::GenesisButton;
use genesis_core::GenesisEmulator;
use jgenesis_common::frontend::{EmulatorTrait, InputPoller, MappableInputs, TickEffect};
use jgenesis_common::input::Player;
use pce_config::PceButton;
use pce_core::api::PcEngineEmulator;
use smsgg_config::SmsGgButton;
use smsgg_core::SmsGgEmulator;
use snes_config::SnesButton;
use snes_core::api::SnesEmulator;

/// Traduit nos boutons dans ceux de la console.
pub trait Buttons: EmulatorTrait {
    const MAP: &'static [(u32, Self::Button)];
}
macro_rules! map {
    ($emu:ty, $b:ident: $($ours:ident $theirs:ident),*) => {
        impl Buttons for $emu {
            const MAP: &'static [(u32, $b)] = &[
                (button::UP, $b::Up),
                (button::DOWN, $b::Down),
                (button::LEFT, $b::Left),
                (button::RIGHT, $b::Right),
                $((button::$ours, $b::$theirs)),*
            ];
        }
    };
}
// Sur ces manettes, 1 et II sont à gauche, 2 et I à droite, comme B et A.
map!(SmsGgEmulator, SmsGgButton: B Button1, A Button2, START Pause);
map!(PcEngineEmulator, PceButton: A Button1, B Button2, START Run, SELECT Select);
map!(GenesisEmulator, GenesisButton: A A, B B, C C, X X, Y Y, Z Z, START Start, SELECT Mode);
map!(SnesEmulator, SnesButton: A A, B B, X X, Y Y, L L, R R, START Start, SELECT Select);
map!(GameBoyEmulator, GameBoyButton: A A, B B, START Start, SELECT Select);
map!(GameBoyAdvanceEmulator, GbaButton: A A, B B, L L, R R, START Start, SELECT Select);

pub trait Engine {
    fn frame(&mut self, pads: &[u32], out: &mut Out) -> Result<(), String>;
    /// Redonne l'image en cours, sans avancer.
    fn show(&mut self, out: &mut Out);
    fn set_rate(&mut self, hz: u64);
    fn save(&self) -> Vec<u8>;
    fn load(&mut self, data: &[u8]) -> Result<(), String>;
}

pub struct Running<E: Buttons> {
    pub emu: E,
    /// Manettes branchées, aucun bouton enfoncé.
    pub idle: E::Inputs,
}

/// Aucune image ne demande autant de pas : au-delà, le moteur ne rendra plus la main.
const TOO_LONG: u32 = 20_000_000;

struct Hands<I>(I);
impl<I> InputPoller<I> for Hands<I> {
    fn poll(&mut self) -> &I {
        &self.0
    }
    fn set_rumble(&mut self, _: u16) {}
}

impl<E: Buttons> Engine for Running<E> {
    fn frame(&mut self, pads: &[u32], out: &mut Out) -> Result<(), String> {
        let mut inputs = self.idle.clone();
        for (bits, player) in pads.iter().zip([Player::One, Player::Two]) {
            // Appuis seulement : la touche pause de la Master System est commune aux deux joueurs.
            for (_, b) in E::MAP.iter().filter(|m| bits & m.0 != 0) {
                inputs.set_field(*b, player, true);
            }
        }
        let mut hands = Hands(inputs);
        for _ in 0..TOO_LONG {
            match self.emu.tick(&mut out.screen, &mut out.sound, &mut hands, &mut out.battery) {
                Ok(TickEffect::None) => {}
                Ok(TickEffect::FrameRendered) => return Ok(()),
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("le jeu ne rend plus d'image".into())
    }
    fn show(&mut self, out: &mut Out) {
        let _ = self.emu.force_render(&mut out.screen);
    }
    fn set_rate(&mut self, hz: u64) {
        self.emu.update_audio_output_frequency(hz);
    }
    fn save(&self) -> Vec<u8> {
        let mut out = head::<E>();
        out.extend(bincode::encode_to_vec(self.emu.to_save_state(), bincode::config::standard()).unwrap_or_default());
        out
    }
    fn load(&mut self, data: &[u8]) -> Result<(), String> {
        let body = data.strip_prefix(&head::<E>()[..]).ok_or("partie enregistrée par une autre version")?;
        let (state, _) = bincode::decode_from_slice(body, bincode::config::standard().with_limit::<{ 256 << 20 }>())
            .map_err(|_| "partie enregistrée abîmée")?;
        self.emu.load_state(state);
        Ok(())
    }
}

/// Une partie ne se relit qu'avec le moteur qui l'a écrite.
fn head<E: EmulatorTrait>() -> Vec<u8> {
    format!("POYPOY jgenesis {}\n", E::save_state_version()).into_bytes()
}
