//! Clavier et manettes, jusqu'à quatre joueurs. Les manettes connues de SDL marchent
//! sans réglage ; les autres reçoivent une disposition de base, réglable bouton par bouton.

use crate::config::Config;
use crate::journal::log;
use crate::lang::t;
use crate::pads::{Key, Model, KEYS};
use crate::roles::{self, Layout, Role, Scheme, LAYOUTS};
use crate::twins::{self, Census, Twins, View};
use consoles::button;
use nes_core::nes::*;
use sdl2::controller::{Axis, Button, GameController};
use sdl2::joystick::{HatState, Joystick, PowerLevel};
use sdl2::keyboard::{KeyboardState, Scancode};
use sdl2::sys;
use sdl2::{GameControllerSubsystem, JoystickSubsystem};
use std::time::Instant;

/// Bits ajoutés aux boutons de la NES : commandes de l'application.
pub const MENU: u32 = 0x100;
pub const FAST: u32 = 0x200;
pub const SAVE: u32 = 0x400;
pub const LOAD: u32 = 0x800;
pub const REPORT: u32 = 0x1000;
/// Dans les menus seulement : ajoute le jeu aux favoris ou l'en retire.
pub const FAVOURITE: u32 = 0x2000;
pub const PLAYERS: usize = 4;

/// Les croix et les deux boutons d'action ; tout le reste peut manquer sur une manette.
pub const REQUIRED: usize = 6;
/// Ordre des touches dans un réglage enregistré par les versions 0.1 et 0.2.
const OLD: [Key; 9] = [
    Key::Up, Key::Down, Key::Left, Key::Right, Key::East, Key::South, Key::Select, Key::Start, Key::Home,
];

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

/// Où se trouve chaque touche, telle que le joueur l'a montrée.
pub type Map = Vec<(Key, Raw)>;

pub struct Pad {
    joy: Joystick,
    pad: Option<GameController>,
    /// SDL nomme les boutons d'après ce qui est écrit dessus (Nintendo) ou d'après leur place.
    labels: bool,
    guid: String,
    /// Nom des réglages : la manette elle-même quand elle a un numéro de série, sinon son type.
    slot: String,
    /// Trois premiers octets de l'adresse Bluetooth : le fabricant.
    maker: String,
    /// Position des axes au repos : certaines gâchettes reposent à une extrémité.
    rest: Vec<i16>,
    /// Axes des gâchettes : au repos ils sont à fond d'un côté, ou à zéro avant le premier appui.
    triggers: Vec<u32>,
    custom: Option<Map>,
    /// Rang dans `roles::schemes` : quels boutons font A et B.
    scheme: usize,
    /// Rôles changés par le joueur, pour chaque disposition.
    roles: [Vec<(Key, Role)>; LAYOUTS.len()],
    /// Disposition de la console en cours.
    layout: Layout,
    /// Select et Start viennent d'être tenus ensemble, et l'un des deux l'est encore.
    chord: bool,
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

/// Fabricant 8BitDo : ses manettes en mode Switch se présentent comme une Nintendo.
const EIGHTBITDO: &str = "e4-17-d8";

impl Pad {
    pub fn id(&self) -> u32 {
        self.joy.instance_id()
    }
    /// Nom à montrer : celui de l'image si elle a été choisie ou devinée au fabricant.
    pub fn name(&self) -> String {
        if self.model != self.auto_model || self.disguised() { self.model.name().into() } else { self.joy.name() }
    }
    fn disguised(&self) -> bool {
        self.maker == EIGHTBITDO && self.guid.get(8..12) == Some("7e05")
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
            "{} (annoncée « {} », fabricant {}), joueur {}, image {}, {kind}, {}, {} boutons, {axes} axes, {hats} croix, {id}, repos {:?}, {}",
            self.name(), self.joy.name(), if self.maker.is_empty() { "inconnu" } else { &self.maker },
            self.player + 1, self.model.key(), self.roles_text(), j.num_buttons(), self.rest, self.power()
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
            || self.joy.name().contains("Xbox 360 Controller")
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
        let all = roles::schemes(self.model.nintendo(), self.model.shows(Key::North));
        *all.get(self.scheme).unwrap_or(&all[0])
    }
    pub fn role(&self, k: Key) -> Role {
        let own = self.own_roles().iter().find(|r| r.0 == k).map(|r| r.1);
        own.unwrap_or_else(|| self.usual(k))
    }
    fn usual(&self, k: Key) -> Role {
        Role::usual(k, self.scheme(), self.layout, self.model.shows(Key::North))
    }
    fn own_roles(&self) -> &Vec<(Key, Role)> {
        &self.roles[self.layout as usize]
    }
    pub fn layout(&self) -> Layout {
        self.layout
    }
    /// Touches que cette manette peut avoir, dans l'ordre des questions du réglage.
    pub fn keys(&self) -> Vec<Key> {
        let (buttons, axes) = (self.joy.num_buttons(), self.joy.num_axes());
        let has = |k: &Key| match k {
            Key::North | Key::West => self.model.shows(Key::North),
            Key::L | Key::R => buttons >= 8,
            Key::L2 | Key::R2 => buttons + self.triggers.len() as u32 >= 12,
            k if *k as u32 >= Key::StickL as u32 => axes >= 4,
            _ => true,
        };
        KEYS.into_iter().filter(has).collect()
    }
    /// « SAUT A : A ou X, COURSE B : B ou Y »
    pub fn scheme_text(&self) -> String {
        let list = |role: Role| {
            let keys = self.keys().into_iter().filter(|k| self.role(*k) == role);
            let v: Vec<_> = keys.map(|k| self.model.label(k)).collect();
            if v.is_empty() { "-".into() } else { v.join(t(" ou ", " or ")) }
        };
        if self.layout == Layout::Two {
            return format!("{} {}, {} {}", t("SAUT A :", "JUMP A:"), list(Role::A), t("COURSE B :", "RUN B:"), list(Role::B));
        }
        let all: Vec<String> = self.layout.actions().iter().map(|r| format!("{}={}", r.name(), list(*r))).collect();
        all.join(" ")
    }
    /// Rôles changés par le joueur, pour le journal et le fichier de réglages.
    fn roles_text(&self) -> String {
        let v: Vec<String> = self.own_roles().iter().map(|(k, r)| format!("{k:?}={r:?}")).collect();
        if v.is_empty() { "touches habituelles".into() } else { v.join(",") }
    }

    /// Touches enfoncées sur la manette, à leur vraie place.
    fn physical(&self) -> u32 {
        let mut lit = 0;
        if let Some(p) = &self.pad {
            // Même place sur la manette, que SDL lise le nom du bouton ou sa position.
            let [ka, kb, kx, ky] = if self.labels {
                [Key::East, Key::South, Key::North, Key::West]
            } else {
                [Key::South, Key::East, Key::West, Key::North]
            };
            for (button, key) in [
                (Button::A, ka),
                (Button::B, kb),
                (Button::X, kx),
                (Button::Y, ky),
                (Button::Back, Key::Select),
                (Button::Start, Key::Start),
                (Button::DPadUp, Key::Up),
                (Button::DPadDown, Key::Down),
                (Button::DPadLeft, Key::Left),
                (Button::DPadRight, Key::Right),
                (Button::Guide, Key::Home),
                (Button::LeftShoulder, Key::L),
                (Button::RightShoulder, Key::R),
                (Button::LeftStick, Key::StickL),
                (Button::RightStick, Key::StickR),
            ] {
                if p.button(button) {
                    lit |= key.bit();
                }
            }
            // Une gâchette pas encore touchée peut être annoncée à mi-course.
            for (axis, key) in [(Axis::TriggerLeft, Key::L2), (Axis::TriggerRight, Key::R2)] {
                if p.axis(axis) > 20_000 {
                    lit |= key.bit();
                }
            }
            lit |= stick(p.axis(Axis::LeftX), p.axis(Axis::LeftY), [Key::LUp, Key::LDown, Key::LLeft, Key::LRight]);
            lit |= stick(p.axis(Axis::RightX), p.axis(Axis::RightY), [Key::RUp, Key::RDown, Key::RLeft, Key::RRight]);
        } else if self.custom.is_none() {
            // Disposition la plus courante des manettes USB façon NES.
            for (raw, key) in [
                (Raw::Button(0), Key::South),
                (Raw::Button(1), Key::East),
                (Raw::Button(2), Key::West),
                (Raw::Button(3), Key::North),
                (Raw::Button(8), Key::Select),
                (Raw::Button(9), Key::Start),
                (Raw::Hat(0, 1), Key::Up),
                (Raw::Hat(0, 2), Key::Right),
                (Raw::Hat(0, 4), Key::Down),
                (Raw::Hat(0, 8), Key::Left),
            ] {
                if self.held(raw) {
                    lit |= key.bit();
                }
            }
            let (x, y) = (self.joy.axis(0).unwrap_or(0), self.joy.axis(1).unwrap_or(0));
            lit |= stick(x, y, [Key::Up, Key::Down, Key::Left, Key::Right]);
        }
        // Ce que le joueur a montré passe avant.
        for (key, raw) in self.custom.iter().flatten() {
            lit = if self.held(*raw) { lit | key.bit() } else { lit & !key.bit() };
        }
        // Certaines manettes sans stick envoient leur croix comme un stick.
        if !self.model.has_sticks() {
            for (from, to) in
                [(Key::LUp, Key::Up), (Key::LDown, Key::Down), (Key::LLeft, Key::Left), (Key::LRight, Key::Right)]
            {
                if lit & from.bit() != 0 {
                    lit = lit & !from.bit() | to.bit();
                }
            }
        }
        lit
    }

    /// Lit la manette : boutons pour le jeu selon le réglage, et boutons pour les menus,
    /// qui ne changent jamais pour qu'un réglage raté reste facile à refaire.
    fn read(&mut self, turbo: bool) -> (u32, u32) {
        self.lit = self.physical();
        let on = || KEYS.into_iter().filter(|k| self.lit & k.bit() != 0);
        let mut game = on().fold(0, |r, k| r | self.role(k).bits(turbo));
        let usual = roles::schemes(self.model.nintendo(), true)[0];
        let mut menu = on().fold(0, |r, k| {
            r | if k == Key::West { FAVOURITE } else { Role::usual(k, usual, Layout::Two, true).bits(true) }
        });
        // Select et Start ensemble ouvrent toujours le menu, quel que soit leur rôle.
        let both = Key::Select.bit() | Key::Start.bit();
        let both_roles = (BTN_SELECT | BTN_START) as u32;
        if self.lit & both == both || game & both_roles == both_roles {
            self.chord = true;
        } else if self.lit & both == 0 && game & both_roles == 0 {
            self.chord = false;
        }
        // Les deux doigts ne se lèvent jamais ensemble : la touche encore tenue ne doit pas
        // compter seule, sinon Start validerait « Reprendre » et refermerait le menu.
        if self.chord {
            (game, menu) = (MENU, MENU);
        }
        (game, menu)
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

/// `keys` : haut, bas, gauche, droite.
fn stick(x: i16, y: i16, keys: [Key; 4]) -> u32 {
    const DEAD: i16 = 16_000;
    let on = [y < -DEAD, y > DEAD, x < -DEAD, x > DEAD];
    keys.iter().zip(on).filter(|k| k.1).map(|k| k.0.bit()).sum()
}

pub struct Input {
    joys: JoystickSubsystem,
    ctrls: GameControllerSubsystem,
    pub pads: Vec<Pad>,
    /// Copies virtuelles d'une manette déjà présente : ni montrées, ni lues.
    pub copies: Vec<Pad>,
    twins: Twins,
    clock: Instant,
    census: Option<Census>,
    layout: Layout,
}

impl Input {
    pub fn new(joys: JoystickSubsystem, ctrls: GameControllerSubsystem) -> Self {
        Input { joys, ctrls, pads: Vec::new(), copies: Vec::new(), twins: Twins::default(), clock: Instant::now(), census: None, layout: Layout::Two }
    }
    /// Les touches suivent la console choisie.
    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        self.pads.iter_mut().chain(&mut self.copies).for_each(|p| p.layout = layout);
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
        // SAFETY : la manette vient d'être ouverte ; un numéro de série absent donne un pointeur nul.
        let serial = unsafe {
            let p = sys::SDL_JoystickGetSerial(sys::SDL_JoystickFromInstanceID(joy.instance_id() as sys::SDL_JoystickID));
            if p.is_null() { String::new() } else { std::ffi::CStr::from_ptr(p).to_string_lossy().to_lowercase() }
        };
        let maker = if serial.len() == 17 { serial.get(..8).unwrap_or("").to_string() } else { String::new() };
        // Une empreinte, pas l'adresse elle-même : le fichier de réglages peut être envoyé.
        let slot = match serial.as_str() {
            "" => guid.clone(),
            s => format!("{guid}-{:08x}", nes_core::rom::fingerprint(s.as_bytes())),
        };
        // Sans réglage propre à cette manette, celui des manettes du même type.
        let saved = |what: &str| [&slot, &guid].into_iter().find_map(|id| cfg.get(&format!("{what}.{id}")));
        let custom = load_map(cfg, saved("boutons"), &guid, pad.is_some());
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
        let auto_model = match Model::guess(&joy.name(), &guid, joy.num_axes()) {
            Model::SwitchPro if maker == EIGHTBITDO => Model::Sn30Pro,
            m => m,
        };
        let model = saved("image").and_then(Model::from_key).unwrap_or(auto_model);
        let player = self.free_player();
        let triggers = if pad.is_some() { trigger_axes(joy.instance_id()) } else { Vec::new() };
        let scheme = saved("ab").and_then(|v| v.parse().ok()).unwrap_or(0);
        let roles = LAYOUTS.map(|l| saved(l.setting()).map(roles::parse).unwrap_or_default());
        let new = Pad { joy, pad, labels, guid, slot, maker, rest, triggers, custom, scheme, roles, layout: self.layout, chord: false, player, model, auto_model, lit: 0 };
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
        cfg.set(&format!("image.{}", p.slot), p.model.key());
    }
    /// Change les boutons qui font A et B, parmi les choix tout faits.
    pub fn next_scheme(&mut self, i: usize, cfg: &mut Config) {
        let p = &mut self.pads[i];
        let face = |k: Key| matches!(k, Key::East | Key::South | Key::North | Key::West);
        if p.own_roles().iter().any(|r| face(r.0)) {
            p.roles[p.layout as usize].retain(|r| !face(r.0));
            p.scheme = 0;
        } else {
            p.scheme = (p.scheme + 1) % roles::schemes(p.model.nintendo(), p.model.shows(Key::North)).len();
        }
        cfg.set(&format!("ab.{}", p.slot), p.scheme);
        self.keep_roles(i, cfg);
        log(format!("{} : {}", self.pads[i].name(), self.pads[i].scheme_text()));
    }
    pub fn set_role(&mut self, i: usize, k: Key, role: Role, cfg: &mut Config) {
        let p = &mut self.pads[i];
        p.roles[p.layout as usize].retain(|r| r.0 != k);
        if p.usual(k) != role {
            p.roles[p.layout as usize].push((k, role));
        }
        self.keep_roles(i, cfg);
    }
    /// Remet les rôles habituels et oublie les touches montrées par le joueur.
    pub fn reset_keys(&mut self, i: usize, cfg: &mut Config) {
        let p = &mut self.pads[i];
        p.roles[p.layout as usize].clear();
        p.scheme = 0;
        if p.pad.is_some() {
            p.custom = None;
            cfg.set(&format!("boutons.{}", p.slot), "");
        }
        cfg.set(&format!("ab.{}", p.slot), 0);
        self.keep_roles(i, cfg);
        log(format!("{} : touches remises comme au début", self.pads[i].name()));
    }
    fn keep_roles(&self, i: usize, cfg: &mut Config) {
        let p = &self.pads[i];
        cfg.set(&format!("{}.{}", p.layout.setting(), p.slot), if p.own_roles().is_empty() { String::new() } else { p.roles_text() });
    }
    pub fn customize(&mut self, i: usize, map: Map, cfg: &mut Config) {
        let p = &mut self.pads[i];
        let text = map_text(&map);
        log(format!("Manette réglée : {} = {text}", p.name()));
        cfg.set(&format!("boutons.{}", p.slot), text);
        p.custom = Some(map);
    }

    /// Boutons des quatre joueurs ; le clavier joue avec la première manette.
    /// Sans multitap, les manettes 3 et 4 jouent avec les joueurs 1 et 2.
    /// Rend aussi les boutons pour les menus, toutes manettes confondues.
    pub fn read(&mut self, keys: &KeyboardState, four: bool) -> ([u32; PLAYERS], u32) {
        let (mut r, mut menu) = ([0u32; PLAYERS], 0);
        // Quinze appuis par seconde.
        let turbo = self.clock.elapsed().as_millis() / 33 % 2 == 0;
        for p in &mut self.pads {
            let n = if four { p.player } else { p.player & 1 };
            let (game, nav) = p.read(turbo);
            r[n] |= game;
            menu |= nav;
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
                menu |= bit as u32;
                if self.layout != Layout::MegaDrive || !matches!(bit, BTN_A | BTN_B) {
                    r[0] |= bit as u32;
                }
            }
        }
        let more: &[(Scancode, u32)] = match self.layout {
            Layout::Two => &[],
            Layout::MegaDrive => &[
                (Scancode::Z, button::A), (Scancode::X, button::B), (Scancode::C, button::C),
                (Scancode::A, button::X), (Scancode::S, button::Y), (Scancode::D, button::Z),
            ],
            Layout::Snes => &[
                (Scancode::S, button::X), (Scancode::A, button::Y), (Scancode::Q, button::L), (Scancode::W, button::R),
            ],
            Layout::Advance => &[(Scancode::A, button::L), (Scancode::S, button::R)],
        };
        r[0] |= more.iter().filter(|k| keys.is_scancode_pressed(k.0)).fold(0, |a, k| a | k.1);
        if keys.is_scancode_pressed(Scancode::F2) {
            menu |= FAVOURITE;
        }
        (r.map(clean), clean(menu))
    }
}

/// Gauche et droite ensemble sont impossibles sur la vraie croix et font planter des jeux.
fn clean(mut b: u32) -> u32 {
    let lr = (BTN_LEFT | BTN_RIGHT) as u32;
    let ud = (BTN_UP | BTN_DOWN) as u32;
    if b & lr == lr {
        b &= !lr;
    }
    if b & ud == ud {
        b &= !ud;
    }
    b
}

/// `known` : SDL connaît la manette.
fn load_map(cfg: &Config, saved: Option<&str>, guid: &str, known: bool) -> Option<Map> {
    if let Some(text) = saved {
        // L'ancien réglage d'une manette connue disait des rôles, pas des places : on repart de SDL.
        return if known && !text.contains('=') { None } else { parse_map(text) };
    }
    if known {
        return None;
    }
    // Réglage du prototype 1 : haut, bas, gauche, droite, Select, Start, B, A.
    let v: Vec<Raw> = cfg.get(&format!("manette.{guid}"))?.split(',').map(Raw::decode).collect::<Option<_>>()?;
    let keys = [Key::Up, Key::Down, Key::Left, Key::Right, Key::Select, Key::Start, Key::South, Key::East];
    (v.len() == keys.len()).then(|| keys.into_iter().zip(v).collect())
}
fn map_text(map: &Map) -> String {
    map.iter().map(|(k, r)| format!("{k:?}={}", r.encode())).collect::<Vec<_>>().join(",")
}
fn parse_map(s: &str) -> Option<Map> {
    if s.contains('=') {
        let one = |s: &str| s.split_once('=').and_then(|(k, r)| Some((Key::from_name(k)?, Raw::decode(r)?)));
        return s.split(',').map(one).collect();
    }
    let all: Vec<&str> = s.split(',').collect();
    let one = |(k, r): (Key, &str)| if r == "-" { None } else { Some(Raw::decode(r).map(|r| (k, r))) };
    if all.len() == OLD.len() { OLD.into_iter().zip(all).filter_map(one).collect() } else { None }
}

/// Nom d'un bouton de la console, pour le journal.
pub fn names(buttons: u32) -> String {
    let more = [
        (button::C, "C"), (button::X, "X"), (button::Y, "Y"), (button::Z, "Z"), (button::L, "L"), (button::R, "R"),
    ];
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
    let all = all.map(|b| (b.0 as u32, b.1)).into_iter().chain(more);
    let on: Vec<&str> = all.filter(|b| buttons & b.0 != 0).map(|b| b.1).collect();
    if on.is_empty() { "rien".into() } else { on.join(" + ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglage_de_manette_relu() {
        let map: Map = vec![
            (Key::Up, Raw::Hat(0, 1)),
            (Key::Left, Raw::Axis(0, false)),
            (Key::RRight, Raw::Axis(10, true)),
            (Key::L2, Raw::Button(12)),
        ];
        assert_eq!(parse_map(&map_text(&map)), Some(map));
        // Réglage des versions 0.1 et 0.2 : neuf touches dans un ordre fixe.
        let old = parse_map("b11,b12,b13,b14,b0,b1,b4,-,b5").unwrap();
        assert_eq!((old.len(), old[4], old[7]), (8, (Key::East, Raw::Button(0)), (Key::Home, Raw::Button(5))));
        for bad in ["", "b1,b2", "b1,,,,,,,,", "Up=", "Rien=b1"] {
            assert_eq!(parse_map(bad), None, "{bad}");
        }
    }
    #[test]
    fn directions_opposees_annulees() {
        assert_eq!(clean((BTN_LEFT | BTN_RIGHT | BTN_A) as u32), BTN_A as u32);
    }
}
