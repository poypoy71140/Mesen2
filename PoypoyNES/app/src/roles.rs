//! Ce que fait chaque touche d'une manette : un bouton de la console, un tir automatique ou
//! une commande de l'application.

use crate::input::{FAST, LOAD, MENU, REPORT, SAVE};
use crate::lang::t;
use crate::pads::Key;
use consoles::button;
use nes_core::nes::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Rien,
    Haut,
    Bas,
    Gauche,
    Droite,
    A,
    B,
    C,
    X,
    Y,
    Z,
    L,
    R,
    TurboA,
    TurboB,
    Select,
    Start,
    Menu,
    Rapide,
    Enregistrer,
    Charger,
    Defaut,
}
const ALL: [Role; 22] = [
    Role::Rien, Role::Haut, Role::Bas, Role::Gauche, Role::Droite, Role::A, Role::B, Role::C, Role::X, Role::Y, Role::Z,
    Role::L, Role::R, Role::TurboA, Role::TurboB, Role::Select, Role::Start, Role::Menu, Role::Rapide, Role::Enregistrer,
    Role::Charger, Role::Defaut,
];

/// Boutons d'action de la console ; chaque disposition garde ses propres réglages.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// Deux boutons : NES, Master System, Game Gear, Game Boy, PC Engine.
    Two,
    MegaDrive,
    Snes,
    Advance,
}
pub const LAYOUTS: [Layout; 4] = [Layout::Two, Layout::MegaDrive, Layout::Snes, Layout::Advance];
impl Layout {
    /// Nom du réglage des rôles ; le premier est celui des versions sans autre console que la NES.
    pub fn setting(self) -> &'static str {
        ["roles", "roles-md", "roles-snes", "roles-gba"][self as usize]
    }
    pub fn name(self) -> &'static str {
        [t("consoles à 2 boutons", "2-button consoles"), "Mega Drive", "Super Nintendo", "Game Boy Advance"][self as usize]
    }
    /// Boutons d'action, dans l'ordre où les montrer.
    pub fn actions(self) -> &'static [Role] {
        match self {
            Layout::Two => &[Role::A, Role::B],
            Layout::MegaDrive => &[Role::A, Role::B, Role::C, Role::X, Role::Y, Role::Z],
            Layout::Snes => &[Role::A, Role::B, Role::X, Role::Y, Role::L, Role::R],
            Layout::Advance => &[Role::A, Role::B, Role::L, Role::R],
        }
    }
    /// Vrai si le joueur choisit quels boutons du losange font A et B.
    pub fn has_schemes(self) -> bool {
        matches!(self, Layout::Two | Layout::Advance)
    }
}

/// Boutons du losange qui font A ; les autres font B.
pub type Scheme = [Key; 2];
const RIGHT: Scheme = [Key::East, Key::North];
const BOTTOM: Scheme = [Key::South, Key::East];
const SWAPPED: Scheme = [Key::South, Key::West];
const XBOX: Scheme = [Key::South, Key::North];
const XBOX_SWAPPED: Scheme = [Key::East, Key::West];

/// Choix de A et B proposés, le premier étant l'habituel.
pub fn schemes(nintendo: bool, diamond: bool) -> &'static [Scheme] {
    match (nintendo, diamond) {
        (true, true) => &[RIGHT, BOTTOM, SWAPPED],
        (true, false) => &[RIGHT, SWAPPED],
        _ => &[XBOX, XBOX_SWAPPED],
    }
}

impl Role {
    /// Rôle d'une touche tant que le joueur n'a rien changé.
    /// `diamond` : la manette a quatre boutons d'action.
    pub fn usual(k: Key, scheme: Scheme, layout: Layout, diamond: bool) -> Role {
        // Mêmes places que sur la manette d'origine.
        match (layout, k) {
            (Layout::MegaDrive, Key::East) => return Role::C,
            (Layout::MegaDrive, Key::South) => return Role::B,
            (Layout::MegaDrive, Key::West) => return Role::A,
            (Layout::MegaDrive, Key::Select) if !diamond => return Role::A,
            (Layout::MegaDrive, Key::L) => return Role::X,
            (Layout::MegaDrive, Key::North) => return Role::Y,
            (Layout::MegaDrive, Key::R) => return Role::Z,
            (Layout::Snes, Key::East) => return Role::A,
            (Layout::Snes, Key::South) => return Role::B,
            (Layout::Snes, Key::North) => return Role::X,
            (Layout::Snes, Key::West) => return Role::Y,
            (Layout::Snes | Layout::Advance, Key::L) => return Role::L,
            (Layout::Snes | Layout::Advance, Key::R) => return Role::R,
            _ => {}
        }
        match k {
            Key::Up | Key::LUp => Role::Haut,
            Key::Down | Key::LDown => Role::Bas,
            Key::Left | Key::LLeft => Role::Gauche,
            Key::Right | Key::LRight => Role::Droite,
            Key::East | Key::South | Key::North | Key::West => if scheme.contains(&k) { Role::A } else { Role::B },
            Key::Select => Role::Select,
            Key::Start => Role::Start,
            Key::Home => Role::Menu,
            _ => Role::Rien,
        }
    }
    /// `turbo` : le tir automatique appuie en ce moment.
    pub fn bits(self, turbo: bool) -> u32 {
        let b = match self {
            Role::Haut => BTN_UP,
            Role::Bas => BTN_DOWN,
            Role::Gauche => BTN_LEFT,
            Role::Droite => BTN_RIGHT,
            Role::A => BTN_A,
            Role::B => BTN_B,
            Role::C => return button::C,
            Role::X => return button::X,
            Role::Y => return button::Y,
            Role::Z => return button::Z,
            Role::L => return button::L,
            Role::R => return button::R,
            Role::TurboA if turbo => BTN_A,
            Role::TurboB if turbo => BTN_B,
            Role::Rien | Role::TurboA | Role::TurboB => 0,
            Role::Select => BTN_SELECT,
            Role::Start => BTN_START,
            Role::Menu => return MENU,
            Role::Rapide => return FAST,
            Role::Enregistrer => return SAVE,
            Role::Charger => return LOAD,
            Role::Defaut => return REPORT,
        };
        b as u32
    }
    pub fn name(self) -> &'static str {
        match self {
            Role::Rien => t("Rien", "Nothing"),
            Role::Haut => t("Haut", "Up"),
            Role::Bas => t("Bas", "Down"),
            Role::Gauche => t("Gauche", "Left"),
            Role::Droite => t("Droite", "Right"),
            Role::A => "A",
            Role::B => "B",
            Role::C => "C",
            Role::X => "X",
            Role::Y => "Y",
            Role::Z => "Z",
            Role::L => "L",
            Role::R => "R",
            Role::TurboA => "Turbo A",
            Role::TurboB => "Turbo B",
            Role::Select => "Select",
            Role::Start => "Start",
            Role::Menu => "Menu",
            Role::Rapide => t("Avance rapide", "Fast forward"),
            Role::Enregistrer => t("Enregistrer", "Save"),
            Role::Charger => t("Charger", "Load"),
            Role::Defaut => t("Signaler un défaut", "Report a problem"),
        }
    }
    /// Rôle suivant ou précédent, sans les boutons que la console n'a pas.
    pub fn step(self, dir: i32, layout: Layout) -> Role {
        let extra = [Role::C, Role::X, Role::Y, Role::Z, Role::L, Role::R];
        let all: Vec<Role> = ALL.into_iter().filter(|r| !extra.contains(r) || layout.actions().contains(r)).collect();
        let at = all.iter().position(|r| *r == self).unwrap_or(0) as i32;
        all[(at + dir).rem_euclid(all.len() as i32) as usize]
    }
}

/// Relit « L=TurboA,R=Menu ». Ce qui n'est pas compris garde son rôle habituel.
pub fn parse(s: &str) -> Vec<(Key, Role)> {
    let role = |s: &str| ALL.into_iter().find(|r| format!("{r:?}") == s);
    s.split(',').filter_map(|p| p.split_once('=')).filter_map(|(k, r)| Some((Key::from_name(k)?, role(r)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_relus() {
        assert_eq!(parse("L=TurboA,R2=Menu,Bidon=A,X"), [(Key::L, Role::TurboA), (Key::R2, Role::Menu)]);
        assert!(parse("").is_empty());
    }
    #[test]
    fn courir_a_gauche_sauter_a_droite() {
        for diamond in [true, false] {
            let s = schemes(true, diamond)[0];
            let usual = |k| Role::usual(k, s, Layout::Two, diamond);
            assert_eq!((usual(Key::East), usual(Key::South), usual(Key::West)), (Role::A, Role::B, Role::B));
        }
        let s = schemes(false, true)[0];
        let usual = |k| Role::usual(k, s, Layout::Two, true);
        assert_eq!((usual(Key::South), usual(Key::West)), (Role::A, Role::B));
    }
    #[test]
    fn le_tour_des_roles() {
        assert_eq!((0..16).fold(Role::A, |r, _| r.step(1, Layout::Two)), Role::A);
        assert_eq!(Role::Rien.step(-1, Layout::Two), Role::Defaut);
        assert_eq!((Role::B.step(1, Layout::Two), Role::B.step(1, Layout::MegaDrive)), (Role::TurboA, Role::C));
    }
    #[test]
    fn tous_les_boutons_de_la_console_sont_jouables() {
        for layout in LAYOUTS {
            let s = schemes(true, true)[0];
            let keys = [Key::East, Key::South, Key::North, Key::West, Key::L, Key::R];
            let roles = keys.map(|k| Role::usual(k, s, layout, true));
            assert!(layout.actions().iter().all(|r| roles.contains(r)), "{layout:?}");
        }
    }
}
