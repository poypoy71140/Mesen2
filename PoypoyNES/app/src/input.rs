//! Clavier et manettes, jusqu'à quatre joueurs. Les manettes connues de SDL marchent
//! sans réglage ; les autres reçoivent une disposition de base, réglable bouton par bouton.

use crate::config::Config;
use crate::journal::log;
use crate::lang::t;
use crate::pads::{Key, Model};
use crate::twins::{self, Census, Twins, View};
use nes_core::nes::*;
use sdl2::controller::{Axis, Button, GameController};
use sdl2::joystick::{HatState, Joystick, PowerLevel};
use sdl2::keyboard::{KeyboardState, Scancode};
use sdl2::sys;
use sdl2::{GameControllerSubsystem, JoystickSubsystem};
use std::time::Instant;

/// Bit ajouté aux boutons de la NES : retour au menu.
pub const MENU: u16 = 0x100;
pub const PLAYERS: usize = 4;

/// Ordre des questions de l'écran de réglage.
pub const SETUP: [(u16, Key); 9] = [
    (BTN_UP as u16, Key::Up),
    (BTN_DOWN as u16, Key::Down),
    (BTN_LEFT as u16, Key::Left),
    (BTN_RIGHT as u16, Key::Right),
    (BTN_A as u16, Key::East),
    (BTN_B as u16, Key::South),
    (BTN_SELECT as u16, Key::Select),
    (BTN_START as u16, Key::Start),
    (MENU, Key::Home),
];
/// Certaines manettes n'ont pas les derniers : on peut les passer.
pub const FIRST_OPTIONAL: usize = 6;

/// Un bouton, un côté d'un axe ou une direction de croix, tels que la manette les envoie.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Raw {
    Button(u32),
    Axis(u32, bool),
    Hat(u32, u8),
}
impl Raw {
    pub fn encode(self) -> String {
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

pub type Map = Vec<Option<Raw>>;

pub struct Pad {
    joy: Joystick,
    pad: Option<GameController>,
    /// SDL nomme les boutons d'après ce qui est écrit dessus (Nintendo) ou d'après leur place.
    labels: bool,
    guid: String,
    /// Position des axes au repos : certaines gâchettes reposent à une extrémité.
    rest: Vec<i16>,
    /// Axes des gâchettes : au repos ils sont à fond d'un côté, ou à zéro avant le premier appui.
    triggers: Vec<u32>,
    custom: Option<Map>,
    /// Rang dans `schemes` : quels boutons font A et B.
    scheme: usize,
    pub player: usize,
    pub model: Model,
    pub auto_model: Model,
    /// Boutons enfoncés, tels qu'ils sont placés sur la manette (un bit par `Key`).
    pub lit: u32,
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

/// Boutons qui font A ; les autres du losange font B.
type Scheme = [Key; 2];
const RIGHT: Scheme = [Key::East, Key::North];
const BOTTOM: Scheme = [Key::South, Key::East];
const SWAPPED: Scheme = [Key::South, Key::West];
const XBOX: Scheme = [Key::South, Key::North];
const XBOX_SWAPPED: Scheme = [Key::East, Key::West];
const FACE: [Key; 4] = [Key::East, Key::South, Key::North, Key::West];

/// Choix de A et B proposés, le premier étant l'habituel. `labels` : manette Nintendo.
fn schemes(labels: bool, diamond: bool) -> &'static [Scheme] {
    match (labels, diamond) {
        (true, true) => &[RIGHT, BOTTOM, SWAPPED],
        (true, false) => &[RIGHT, SWAPPED],
        _ => &[XBOX, XBOX_SWAPPED],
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
    /// « Sans fil, batterie pleine »…
    pub fn power(&self) -> &'static str {
        match self.joy.power_level() {
            Ok(PowerLevel::Wired) => t("Filaire", "Wired"),
            Ok(PowerLevel::Empty) => t("Batterie presque vide", "Battery almost empty"),
            Ok(PowerLevel::Low) => t("Batterie faible", "Low battery"),
            Ok(PowerLevel::Medium) => t("Batterie moyenne", "Medium battery"),
            Ok(PowerLevel::Full) => t("Batterie pleine", "Full battery"),
            _ => "",
        }
    }
    /// Ce que la manette dit d'elle-même, pour le journal.
    pub fn details(&self) -> String {
        let j = &self.joy;
        let kind = if self.custom.is_some() {
            "réglée par le joueur"
        } else if self.pad.is_some() {
            "connue"
        } else {
            "inconnue"
        };
        let (axes, hats) = (j.num_axes(), j.num_hats());
        let id = &self.guid;
        format!(
            "{}, joueur {}, image {}, {kind}, {}, {} boutons, {axes} axes, {hats} croix, {id}, repos {:?}, {}",
            self.name(), self.player + 1, self.model.key(), self.scheme_text(), j.num_buttons(), self.rest, self.power()
        )
    }
    pub fn held(&self, r: Raw) -> bool {
        match r {
            Raw::Button(n) => self.joy.button(n).unwrap_or(false),
            Raw::Axis(n, plus) if self.triggers.contains(&n) => plus && self.joy.axis(n).unwrap_or(0) > 8_000,
            Raw::Axis(n, plus) => {
                let v = self.joy.axis(n).unwrap_or(0) as i32 - *self.rest.get(n as usize).unwrap_or(&0) as i32;
                if plus { v > 14_000 } else { v < -14_000 }
            }
            Raw::Hat(n, d) => self.joy.hat(n).is_ok_and(|h| hat_bits(h) & d != 0),
        }
    }
    /// Se présente comme une Xbox 360, ce que font les manettes virtuelles.
    fn x360(&self) -> bool {
        (self.guid.get(8..12) == Some("5e04") && matches!(self.guid.get(16..20), Some("8e02" | "8f02")))
            || self.name().contains("Xbox 360 Controller")
    }
    /// Boutons et croix enfoncés, un bit chacun, quel que soit le réglage.
    fn down(&self) -> u64 {
        let j = &self.joy;
        let buttons = (0..j.num_buttons().min(56)).filter(|n| j.button(*n).unwrap_or(false)).map(|n| 1 << n).sum::<u64>();
        let hat = if j.num_hats() > 0 { j.hat(0).map_or(0, hat_bits) } else { 0 };
        buttons | (hat as u64) << 56
    }
    /// Première commande actionnée, pour l'écran de réglage.
    pub fn any(&self, ignored: &[Raw]) -> Option<Raw> {
        let j = &self.joy;
        let hats = (0..j.num_hats()).flat_map(|n| [1, 2, 4, 8].map(|d| Raw::Hat(n, d)));
        let axes = (0..j.num_axes()).flat_map(|n| [Raw::Axis(n, false), Raw::Axis(n, true)]);
        (0..j.num_buttons()).map(Raw::Button).chain(hats).chain(axes).find(|r| self.held(*r) && !ignored.contains(r))
    }

    fn scheme(&self) -> Scheme {
        let all = schemes(self.labels, self.model.shows(Key::North));
        *all.get(self.scheme).unwrap_or(&all[0])
    }
    /// « A = A ou X, B = B ou Y », ou vide pour une manette réglée bouton par bouton.
    pub fn scheme_text(&self) -> String {
        if self.custom.is_some() || self.pad.is_none() {
            return t("boutons réglés", "custom buttons").into();
        }
        let a = self.scheme();
        let list = |on: bool| {
            let keys = FACE.iter().filter(|k| self.model.shows(**k) && a.contains(k) == on);
            keys.map(|k| self.model.label(*k)).collect::<Vec<_>>().join(t(" ou ", " or "))
        };
        format!("{} {}, {} {}", t("SAUT A :", "JUMP A:"), list(true), t("COURSE B :", "RUN B:"), list(false))
    }

    /// Lit la manette : rend les boutons pour la console et note ceux à allumer sur l'image.
    fn read(&mut self) -> u16 {
        let (mut r, mut lit) = (0u16, 0u32);
        let mut on = |bit: u16, key: Key| {
            r |= bit;
            lit |= key.bit();
        };
        let (a, b, sel, start) = (BTN_A as u16, BTN_B as u16, BTN_SELECT as u16, BTN_START as u16);
        let dirs = [
            (BTN_UP as u16, Key::Up),
            (BTN_DOWN as u16, Key::Down),
            (BTN_LEFT as u16, Key::Left),
            (BTN_RIGHT as u16, Key::Right),
        ];
        let mut stick_dirs = 0;
        if let Some(map) = &self.custom {
            for (raw, (bit, key)) in map.iter().zip(SETUP) {
                if raw.is_some_and(|raw| self.held(raw)) {
                    on(bit, key);
                }
            }
        } else if let Some(p) = &self.pad {
            // Même place sur la manette, que SDL lise le nom du bouton ou sa position.
            let [ka, kb, kx, ky] = if self.labels {
                [Key::East, Key::South, Key::North, Key::West]
            } else {
                [Key::South, Key::East, Key::West, Key::North]
            };
            let scheme = self.scheme();
            let face = |k: Key| if scheme.contains(&k) { a } else { b };
            for (button, bit, key) in [
                (Button::A, face(ka), ka),
                (Button::B, face(kb), kb),
                (Button::X, face(kx), kx),
                (Button::Y, face(ky), ky),
                (Button::Back, sel, Key::Select),
                (Button::Start, start, Key::Start),
                (Button::DPadUp, dirs[0].0, Key::Up),
                (Button::DPadDown, dirs[1].0, Key::Down),
                (Button::DPadLeft, dirs[2].0, Key::Left),
                (Button::DPadRight, dirs[3].0, Key::Right),
                (Button::Guide, MENU, Key::Home),
                (Button::LeftShoulder, 0, Key::L),
                (Button::RightShoulder, 0, Key::R),
                (Button::LeftStick, 0, Key::StickL),
                (Button::RightStick, 0, Key::StickR),
            ] {
                if p.button(button) {
                    on(bit, key);
                }
            }
            // Une gâchette pas encore touchée peut être annoncée à mi-course.
            for (axis, key) in [(Axis::TriggerLeft, Key::L), (Axis::TriggerRight, Key::R)] {
                if p.axis(axis) > 20_000 {
                    on(0, key);
                }
            }
            stick_dirs = stick(p.axis(Axis::LeftX), p.axis(Axis::LeftY));
            if stick_dirs != 0 {
                on(stick_dirs, Key::StickL);
            }
        } else {
            // Disposition la plus courante des manettes USB façon NES.
            for (n, bit, key) in [
                (0, b, Key::South),
                (1, a, Key::East),
                (2, b, Key::West),
                (3, a, Key::North),
                (8, sel, Key::Select),
                (9, start, Key::Start),
            ] {
                if self.held(Raw::Button(n)) {
                    on(bit, key);
                }
            }
            for (d, i) in [(1, 0), (2, 3), (4, 1), (8, 2)] {
                if self.held(Raw::Hat(0, d)) {
                    on(dirs[i].0, dirs[i].1);
                }
            }
            stick_dirs = stick(self.joy.axis(0).unwrap_or(0), self.joy.axis(1).unwrap_or(0));
        }
        if self.pad.is_none() || !self.model.has_sticks() {
            for (bit, key) in dirs {
                if stick_dirs & bit != 0 {
                    on(bit, key);
                }
            }
        }
        self.lit = lit;
        if r & (sel | start) == sel | start {
            r = MENU;
        }
        r
    }

    /// Allume le voyant du bon numéro sur les manettes qui en ont.
    fn show_player(&self) {
        if self.pad.is_some() {
            // SAFETY : SDL accepte tout numéro d'appareil et rend un pointeur nul s'il est inconnu.
            unsafe {
                let c = sys::SDL_GameControllerFromInstanceID(self.id() as sys::SDL_JoystickID);
                if !c.is_null() {
                    sys::SDL_GameControllerSetPlayerIndex(c, self.player as i32);
                }
            }
        }
    }
}

/// Axes que SDL associe aux gâchettes de cette manette.
fn trigger_axes(id: u32) -> Vec<u32> {
    use sys::{SDL_GameControllerAxis::*, SDL_GameControllerBindType::SDL_CONTROLLER_BINDTYPE_AXIS};
    // SAFETY : un pointeur nul est accepté, et `axis` n'est lu que si le lien est un axe.
    [SDL_CONTROLLER_AXIS_TRIGGERLEFT, SDL_CONTROLLER_AXIS_TRIGGERRIGHT]
        .into_iter()
        .filter_map(|axis| unsafe {
            let c = sys::SDL_GameControllerFromInstanceID(id as sys::SDL_JoystickID);
            let bind = sys::SDL_GameControllerGetBindForAxis(c, axis);
            (bind.bindType == SDL_CONTROLLER_BINDTYPE_AXIS).then(|| bind.value.axis as u32)
        })
        .collect()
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
    /// Copies virtuelles d'une manette déjà présente : ni montrées, ni lues.
    pub copies: Vec<Pad>,
    twins: Twins,
    census: Option<Census>,
}

impl Input {
    pub fn new(joys: JoystickSubsystem, ctrls: GameControllerSubsystem) -> Self {
        Input { joys, ctrls, pads: Vec::new(), copies: Vec::new(), twins: Twins::default(), census: None }
    }
    /// Une manette vient d'être branchée ; rend sa place dans la liste.
    pub fn plug(&mut self, index: u32, cfg: &Config) -> Option<usize> {
        let joy = match self.joys.open(index) {
            Ok(j) => j,
            Err(e) => {
                log(format!("Manette détectée mais illisible : {e}"));
                return None;
            }
        };
        if self.pads.iter().chain(&self.copies).any(|p| p.id() == joy.instance_id()) {
            return None;
        }
        let pad = self.ctrls.is_game_controller(index).then(|| self.ctrls.open(index).ok()).flatten();
        let guid = joy.guid().string();
        let rest: Vec<i16> =
            (0..joy.num_axes()).map(|n| joy.axis(n).unwrap_or(0)).map(|v| if v.abs() > 24_000 { v } else { 0 }).collect();
        let custom = load_map(cfg, &guid);
        // SAFETY : `index` vient de l'évènement de branchement.
        let kind = unsafe { sys::SDL_GameControllerTypeForIndex(index as i32) };
        use sys::SDL_GameControllerType::*;
        let labels = matches!(
            kind,
            SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_PRO
                | SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_JOYCON_LEFT
                | SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_JOYCON_RIGHT
                | SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_JOYCON_PAIR
        ) || guid.get(8..12) == Some("7e05");
        let auto_model = Model::guess(&joy.name(), &guid, joy.num_axes());
        let model = cfg.get(&format!("image.{guid}")).and_then(Model::from_key).unwrap_or(auto_model);
        let player = self.free_player();
        let triggers = if pad.is_some() { trigger_axes(joy.instance_id()) } else { Vec::new() };
        let scheme = cfg.get(&format!("ab.{guid}")).and_then(|v| v.parse().ok()).unwrap_or(0);
        let new = Pad { joy, pad, labels, guid, rest, triggers, custom, scheme, player, model, auto_model, lit: 0 };
        log(format!("Manette connectée : {}", new.details()));
        new.show_player();
        self.pads.push(new);
        self.count();
        Some(self.pads.len() - 1)
    }
    fn free_player(&self) -> usize {
        (0..PLAYERS).find(|n| self.pads.iter().all(|p| p.player != *n)).unwrap_or(PLAYERS - 1)
    }
    fn count(&mut self) {
        if self.pads.iter().chain(&self.copies).any(Pad::x360) {
            let census = twins::census();
            if census != self.census {
                log(match census {
                    Some(c) => format!("Manettes Xbox 360 d'après Windows : {} virtuelles, {} vraies", c.simulated, c.real),
                    None => "Manettes Xbox 360 : Windows ne dit pas si elles sont virtuelles".into(),
                });
            }
            self.census = census;
        }
    }
    /// Met de côté les copies, et rend leur place à celles qui jouent pour de vrai.
    /// Rend vrai si la liste des manettes a changé.
    pub fn settle(&mut self) -> bool {
        let all = self.pads.iter().chain(&self.copies);
        let views: Vec<View> = all.map(|p| View { id: p.id(), x360: p.x360(), signed: p.guid.get(8..20) == Some("5e0400008f02"), down: p.down() }).collect();
        let copies = self.twins.update(Instant::now(), &views, self.census);
        let mut changed = false;
        while let Some(i) = self.pads.iter().position(|p| copies.contains(&p.id())) {
            let p = self.pads.remove(i);
            log(format!("Copie virtuelle ignorée : {}, la vraie manette est déjà là", p.name()));
            // La vraie manette prend le numéro libéré.
            if let Some(o) = self.pads.iter_mut().filter(|o| o.player > p.player && !o.x360()).min_by_key(|o| o.player) {
                o.player = p.player;
                o.show_player();
                log(format!("{} devient le joueur {}", o.name(), o.player + 1));
            }
            self.copies.push(p);
            changed = true;
        }
        while let Some(i) = self.copies.iter().position(|p| !copies.contains(&p.id())) {
            let mut p = self.copies.remove(i);
            p.player = self.free_player();
            p.show_player();
            log(format!("{} n'est pas une copie : joueur {}", p.name(), p.player + 1));
            self.pads.push(p);
            changed = true;
        }
        changed
    }
    /// Rend vrai si une manette qui comptait vient de partir.
    pub fn unplug(&mut self, id: u32) -> bool {
        let shown = self.pads.iter().position(|p| p.id() == id).map(|i| self.pads.remove(i));
        let hidden = self.copies.iter().position(|p| p.id() == id).map(|i| self.copies.remove(i));
        let gone = shown.is_some();
        if let Some(p) = shown {
            log(format!("Manette déconnectée : {} (joueur {})", p.name(), p.player + 1));
        } else if let Some(p) = hidden {
            log(format!("Copie virtuelle disparue : {}", p.name()));
        }
        self.count();
        gone
    }
    /// Donne le numéro suivant à cette manette ; celle qui l'avait prend l'ancien.
    pub fn next_player(&mut self, i: usize) {
        let old = self.pads[i].player;
        let new = (old + 1) % PLAYERS;
        if let Some(o) = self.pads.iter_mut().find(|p| p.player == new) {
            o.player = old;
            o.show_player();
        }
        self.pads[i].player = new;
        self.pads[i].show_player();
        log(format!("{} devient le joueur {}", self.pads[i].name(), new + 1));
    }
    pub fn next_model(&mut self, i: usize, cfg: &mut Config) {
        let p = &mut self.pads[i];
        p.model = p.model.next();
        let key = format!("image.{}", p.guid);
        if p.model == p.auto_model { cfg.remove(&key) } else { cfg.set(&key, p.model.key()) }
    }
    /// Change les boutons qui font A et B. Repart des choix tout faits après un réglage complet.
    pub fn next_scheme(&mut self, i: usize, cfg: &mut Config) {
        let p = &mut self.pads[i];
        if p.pad.is_none() {
            return;
        }
        p.scheme = if p.custom.take().is_some() {
            cfg.remove(&format!("boutons.{}", p.guid));
            cfg.remove(&format!("manette.{}", p.guid));
            0
        } else {
            (p.scheme + 1) % schemes(p.labels, p.model.shows(Key::North)).len()
        };
        cfg.set(&format!("ab.{}", p.guid), p.scheme);
        log(format!("{} : {}", p.name(), p.scheme_text()));
    }
    pub fn customize(&mut self, i: usize, map: Map, cfg: &mut Config) {
        let p = &mut self.pads[i];
        let text: Vec<String> = map.iter().map(|r| r.map_or("-".into(), Raw::encode)).collect();
        log(format!("Manette réglée : {} = {}", p.name(), text.join(",")));
        cfg.set(&format!("boutons.{}", p.guid), text.join(","));
        p.custom = Some(map);
    }

    /// Boutons des quatre joueurs ; le clavier joue avec la première manette.
    /// Sans multitap, les manettes 3 et 4 jouent avec les joueurs 1 et 2.
    pub fn read(&mut self, keys: &KeyboardState, four: bool) -> [u16; PLAYERS] {
        let mut r = [0u16; PLAYERS];
        for p in &mut self.pads {
            let n = if four { p.player } else { p.player & 1 };
            r[n] |= p.read();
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

fn load_map(cfg: &Config, guid: &str) -> Option<Map> {
    if let Some(m) = cfg.get(&format!("boutons.{guid}")) {
        return parse_map(m);
    }
    // Réglage du prototype 1 : haut, bas, gauche, droite, Select, Start, B, A.
    let v: Option<Vec<Raw>> = cfg.get(&format!("manette.{guid}"))?.split(',').map(Raw::decode).collect();
    let v = v.filter(|v| v.len() == 8)?;
    Some([0, 1, 2, 3, 7, 6, 4, 5].iter().map(|i| Some(v[*i])).chain([None]).collect())
}
fn parse_map(s: &str) -> Option<Map> {
    let one = |s: &str| if s == "-" { Some(None) } else { Raw::decode(s).map(Some) };
    let v: Option<Map> = s.split(',').map(one).collect();
    v.filter(|v| v.len() == SETUP.len())
}

/// Nom d'un bouton de la console, pour le journal.
pub fn names(buttons: u16) -> String {
    let all = [
        (BTN_UP, "haut"),
        (BTN_DOWN, "bas"),
        (BTN_LEFT, "gauche"),
        (BTN_RIGHT, "droite"),
        (BTN_A, "A"),
        (BTN_B, "B"),
        (BTN_SELECT, "Select"),
        (BTN_START, "Start"),
    ];
    let on: Vec<&str> = all.iter().filter(|b| buttons & b.0 as u16 != 0).map(|b| b.1).collect();
    if on.is_empty() { "rien".into() } else { on.join(" + ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglage_de_manette_relu() {
        let map: Map = vec![
            Some(Raw::Hat(0, 1)),
            Some(Raw::Hat(0, 4)),
            Some(Raw::Axis(0, false)),
            Some(Raw::Axis(10, true)),
            Some(Raw::Button(8)),
            Some(Raw::Button(9)),
            None,
            Some(Raw::Button(12)),
            None,
        ];
        let text: Vec<String> = map.iter().map(|r| r.map_or("-".into(), Raw::encode)).collect();
        assert_eq!(parse_map(&text.join(",")), Some(map));
        assert_eq!(parse_map("b1,b2"), None);
        assert_eq!(parse_map("b1,,,,,,,,"), None);
    }
    #[test]
    fn deux_boutons_pour_a_et_deux_pour_b() {
        for labels in [true, false] {
            for diamond in [true, false] {
                for s in schemes(labels, diamond) {
                    // Sans losange, il ne reste que les boutons de droite et du bas.
                    assert!(diamond || !labels || s.contains(&Key::East) != s.contains(&Key::South));
                }
            }
        }
    }
    #[test]
    fn directions_opposees_annulees() {
        assert_eq!(clean((BTN_LEFT | BTN_RIGHT | BTN_A) as u16), BTN_A as u16);
    }
}
