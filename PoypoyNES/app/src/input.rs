//! Clavier et manettes. Les manettes connues de SDL marchent sans réglage ; les
//! autres reçoivent une disposition de base, réglable bouton par bouton.

use crate::config::Config;
use nes_core::nes::*;
use sdl2::controller::{Axis, Button, GameController};
use sdl2::joystick::{HatState, Joystick};
use sdl2::keyboard::{KeyboardState, Scancode};
use sdl2::{GameControllerSubsystem, JoystickSubsystem};

/// Bit ajouté aux boutons de la NES : retour au menu.
pub const MENU: u16 = 0x100;
/// Ordre des questions de l'écran de réglage.
pub const SETUP: [(&str, u8); 8] = [
    ("Haut", BTN_UP),
    ("Bas", BTN_DOWN),
    ("Gauche", BTN_LEFT),
    ("Droite", BTN_RIGHT),
    ("Select", BTN_SELECT),
    ("Start", BTN_START),
    ("B", BTN_B),
    ("A", BTN_A),
];

/// Un bouton, un côté d'un axe ou une direction de croix, tels que la manette les envoie.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Raw {
    Button(u32),
    Axis(u32, bool),
    Hat(u32, u8),
}
impl Raw {
    fn encode(self) -> String {
        match self {
            Raw::Button(n) => format!("b{n}"),
            Raw::Axis(n, plus) => format!("a{n}{}", if plus { '+' } else { '-' }),
            Raw::Hat(n, d) => format!("h{n}.{d}"),
        }
    }
    fn decode(s: &str) -> Option<Raw> {
        let rest = s.get(1..)?;
        match s.as_bytes()[0] {
            b'b' => rest.parse().ok().map(Raw::Button),
            b'a' => {
                let n = rest.get(..rest.len().checked_sub(1)?)?.parse().ok()?;
                Some(Raw::Axis(n, rest.ends_with('+')))
            }
            b'h' => rest.split_once('.').and_then(|(n, d)| Some(Raw::Hat(n.parse().ok()?, d.parse().ok()?))),
            _ => None,
        }
    }
}

pub struct Pad {
    joy: Joystick,
    pad: Option<GameController>,
    guid: String,
    /// Position des axes au repos : certaines gâchettes reposent à une extrémité.
    rest: Vec<i16>,
    custom: Option<Vec<Raw>>,
}

fn hat_bits(h: HatState) -> u8 {
    match h {
        HatState::Centered => 0,
        HatState::Up => 1,
        HatState::Right => 2,
        HatState::Down => 4,
        HatState::Left => 8,
        HatState::RightUp => 3,
        HatState::RightDown => 6,
        HatState::LeftUp => 9,
        HatState::LeftDown => 12,
    }
}

impl Pad {
    pub fn id(&self) -> u32 {
        self.joy.instance_id()
    }
    pub fn name(&self) -> String {
        self.joy.name()
    }
    /// Vrai si la disposition est sûre, réglée par le joueur ou connue de SDL.
    pub fn known(&self) -> bool {
        self.pad.is_some() || self.custom.is_some()
    }
    fn held(&self, r: Raw) -> bool {
        match r {
            Raw::Button(n) => self.joy.button(n).unwrap_or(false),
            Raw::Axis(n, plus) => {
                let v = self.joy.axis(n).unwrap_or(0) as i32 - *self.rest.get(n as usize).unwrap_or(&0) as i32;
                if plus { v > 14_000 } else { v < -14_000 }
            }
            Raw::Hat(n, d) => self.joy.hat(n).is_ok_and(|h| hat_bits(h) & d != 0),
        }
    }
    /// Première commande actionnée, pour l'écran de réglage.
    pub fn any(&self) -> Option<Raw> {
        let j = &self.joy;
        let hats = (0..j.num_hats()).flat_map(|n| [1, 2, 4, 8].map(|d| Raw::Hat(n, d)));
        let axes = (0..j.num_axes()).flat_map(|n| [Raw::Axis(n, false), Raw::Axis(n, true)]);
        (0..j.num_buttons()).map(Raw::Button).chain(hats).chain(axes).find(|r| self.held(*r))
    }
    fn read(&self) -> u16 {
        let mut r = 0u16;
        if let Some(map) = &self.custom {
            for (raw, (_, bit)) in map.iter().zip(SETUP) {
                if self.held(*raw) {
                    r |= bit as u16;
                }
            }
        } else if let Some(p) = &self.pad {
            let table = [
                (Button::A, BTN_A as u16),
                (Button::Y, BTN_A as u16),
                (Button::B, BTN_B as u16),
                (Button::X, BTN_B as u16),
                (Button::Back, BTN_SELECT as u16),
                (Button::Start, BTN_START as u16),
                (Button::DPadUp, BTN_UP as u16),
                (Button::DPadDown, BTN_DOWN as u16),
                (Button::DPadLeft, BTN_LEFT as u16),
                (Button::DPadRight, BTN_RIGHT as u16),
                (Button::Guide, MENU),
            ];
            for (b, bit) in table {
                if p.button(b) {
                    r |= bit;
                }
            }
            r |= stick(p.axis(Axis::LeftX), p.axis(Axis::LeftY));
        } else {
            // Disposition la plus courante des manettes USB façon NES.
            for (n, bit) in [(0, BTN_B), (1, BTN_A), (2, BTN_B), (3, BTN_A), (8, BTN_SELECT), (9, BTN_START)] {
                if self.held(Raw::Button(n)) {
                    r |= bit as u16;
                }
            }
            for (d, bit) in [(1, BTN_UP), (2, BTN_RIGHT), (4, BTN_DOWN), (8, BTN_LEFT)] {
                if self.held(Raw::Hat(0, d)) {
                    r |= bit as u16;
                }
            }
            r |= stick(self.joy.axis(0).unwrap_or(0), self.joy.axis(1).unwrap_or(0));
        }
        if r & (BTN_SELECT | BTN_START) as u16 == (BTN_SELECT | BTN_START) as u16 {
            r = MENU;
        }
        r
    }
}

fn stick(x: i16, y: i16) -> u16 {
    const DEAD: i16 = 16_000;
    let mut r = 0;
    if x < -DEAD { r |= BTN_LEFT }
    if x > DEAD { r |= BTN_RIGHT }
    if y < -DEAD { r |= BTN_UP }
    if y > DEAD { r |= BTN_DOWN }
    r as u16
}

pub struct Input {
    joys: JoystickSubsystem,
    ctrls: GameControllerSubsystem,
    pub pads: Vec<Pad>,
}

impl Input {
    pub fn new(joys: JoystickSubsystem, ctrls: GameControllerSubsystem) -> Self {
        Input { joys, ctrls, pads: Vec::new() }
    }
    /// Une manette vient d'être branchée ; rend sa place dans la liste.
    pub fn plug(&mut self, index: u32, cfg: &Config) -> Option<usize> {
        let joy = self.joys.open(index).ok()?;
        if self.pads.iter().any(|p| p.id() == joy.instance_id()) {
            return None;
        }
        let pad = self.ctrls.is_game_controller(index).then(|| self.ctrls.open(index).ok()).flatten();
        let guid = joy.guid().string();
        let rest = (0..joy.num_axes()).map(|n| joy.axis(n).unwrap_or(0)).map(|v| if v.abs() > 24_000 { v } else { 0 }).collect();
        let custom = cfg.get(&format!("manette.{guid}")).and_then(parse_map);
        self.pads.push(Pad { joy, pad, guid, rest, custom });
        Some(self.pads.len() - 1)
    }
    pub fn unplug(&mut self, id: u32) {
        self.pads.retain(|p| p.id() != id);
    }
    pub fn customize(&mut self, i: usize, map: Vec<Raw>, cfg: &mut Config) {
        let p = &mut self.pads[i];
        let text: Vec<String> = map.iter().map(|r| r.encode()).collect();
        cfg.set(&format!("manette.{}", p.guid), text.join(","));
        p.custom = Some(map);
    }

    /// Boutons des deux joueurs ; le clavier joue avec la première manette.
    pub fn read(&self, keys: &KeyboardState) -> [u16; 2] {
        let mut r = [0u16; 2];
        for (i, p) in self.pads.iter().enumerate() {
            r[i.min(1)] |= p.read();
        }
        // Positions des touches, pas leur nom : sur un clavier français, ce sont W et X.
        for (k, bit) in [
            (Scancode::Up, BTN_UP),
            (Scancode::Down, BTN_DOWN),
            (Scancode::Left, BTN_LEFT),
            (Scancode::Right, BTN_RIGHT),
            (Scancode::X, BTN_A),
            (Scancode::Z, BTN_B),
            (Scancode::Return, BTN_START),
            (Scancode::RShift, BTN_SELECT),
            (Scancode::Backspace, BTN_SELECT),
        ] {
            if keys.is_scancode_pressed(k) {
                r[0] |= bit as u16;
            }
        }
        r.map(clean)
    }
}

/// Gauche et droite ensemble sont impossibles sur la vraie croix et font planter des jeux.
fn clean(mut b: u16) -> u16 {
    let lr = (BTN_LEFT | BTN_RIGHT) as u16;
    let ud = (BTN_UP | BTN_DOWN) as u16;
    if b & lr == lr {
        b &= !lr;
    }
    if b & ud == ud {
        b &= !ud;
    }
    b
}

fn parse_map(s: &str) -> Option<Vec<Raw>> {
    let v: Option<Vec<Raw>> = s.split(',').map(Raw::decode).collect();
    v.filter(|v| v.len() == SETUP.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglage_de_manette_relu() {
        let map = vec![
            Raw::Hat(0, 1),
            Raw::Hat(0, 4),
            Raw::Axis(0, false),
            Raw::Axis(10, true),
            Raw::Button(8),
            Raw::Button(9),
            Raw::Button(0),
            Raw::Button(12),
        ];
        let text: Vec<String> = map.iter().map(|r| r.encode()).collect();
        assert_eq!(parse_map(&text.join(",")), Some(map));
        assert_eq!(parse_map("b1,b2"), None);
        assert_eq!(parse_map("b1,,,,,,,"), None);
    }
    #[test]
    fn directions_opposees_annulees() {
        assert_eq!(clean((BTN_LEFT | BTN_RIGHT | BTN_A) as u16), BTN_A as u16);
    }
}
