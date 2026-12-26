//! Ce que fait chaque touche d'une manette : un bouton de la NES, un tir automatique ou
//! une commande de l'application.

use crate::input::{FAST, LOAD, MENU, REPORT, SAVE};
use crate::lang::t;
use crate::pads::Key;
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
const ALL: [Role; 16] = [
    Role::Rien, Role::Haut, Role::Bas, Role::Gauche, Role::Droite, Role::A, Role::B, Role::TurboA, Role::TurboB,
    Role::Select, Role::Start, Role::Menu, Role::Rapide, Role::Enregistrer, Role::Charger, Role::Defaut,
];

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
    pub fn usual(k: Key, scheme: Scheme) -> Role {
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
    pub fn bits(self, turbo: bool) -> u16 {
        let b = match self {
            Role::Haut => BTN_UP,
            Role::Bas => BTN_DOWN,
            Role::Gauche => BTN_LEFT,
            Role::Droite => BTN_RIGHT,
            Role::A => BTN_A,
            Role::B => BTN_B,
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
        b as u16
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
    pub fn step(self, dir: i32) -> Role {
        let at = ALL.iter().position(|r| *r == self).unwrap_or(0) as i32;
        ALL[(at + dir).rem_euclid(ALL.len() as i32) as usize]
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
            assert_eq!((Role::usual(Key::East, s), Role::usual(Key::South, s)), (Role::A, Role::B));
            assert_eq!(Role::usual(Key::West, s), Role::B);
        }
        let s = schemes(false, true)[0];
        assert_eq!((Role::usual(Key::South, s), Role::usual(Key::West, s)), (Role::A, Role::B));
    }
    #[test]
    fn le_tour_des_roles() {
        assert_eq!((0..ALL.len()).fold(Role::A, |r, _| r.step(1)), Role::A);
        assert_eq!(Role::Rien.step(-1), Role::Defaut);
    }
}
