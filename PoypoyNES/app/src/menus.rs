//! Fenêtres au-dessus de l'accueil ou du jeu : affichage, options, manettes, journal,
//! et menu de pause.

use crate::config::Config;
use crate::game::Console;
use crate::gfx::{self, cut, Gfx, BACK, BAND, BODY, BODY_SHADE, DARK, LIT, PANEL, R, RED, SLOT, VEIL, WHITE};
use crate::input::{Raw, REQUIRED};
use crate::journal::{self, log};
use crate::lang::{t, yes_no};
use crate::library::{self, SLOTS};
use crate::pads::{Key, KEYS};
use crate::video::{Mode, MODES};
use crate::{hz, is_four, Act, App, Nav, Screen};
use nes_core::Region;
use sdl2::video::FullscreenType;
use std::time::Instant;

pub enum Popup {
    /// Rang choisi ; le dernier est le cadre.
    Display(usize),
    Options(usize),
    /// Bouton tenu sur chaque manette, et depuis quand.
    Pads { held: Vec<(u32, Option<Key>, Instant)>, ready: bool },
    /// Réglage : manette, réponses déjà données, attente du relâchement, message.
    Setup {
        pad: usize,
        /// Touches demandées, et réponses déjà données.
        keys: Vec<Key>,
        map: Vec<Option<Raw>>,
        /// Commande dont on attend le relâchement, et depuis quand.
        wait: Option<(Raw, Instant)>,
        /// Commandes qui ne se relâchent jamais : axe mal centré, gâchette au repos.
        ignored: Vec<Raw>,
        error: bool,
        back: bool,
    },
    /// Rôle de chaque touche : manette, ligne choisie, touches enfoncées à l'image d'avant.
    Keys { pad: usize, at: usize, lit: u32 },
    /// Fréquence d'écran à confirmer avant `until`, et réglage où noter la réponse.
    Screen { hz: u32, answer: String, until: Instant },
    /// Première ligne montrée ; `None` suit la fin.
    Journal(Option<usize>),
    /// Dossiers de jeux : ligne choisie.
    Folders(usize),
}

impl Popup {
    pub fn display(cfg: &Config) -> Popup {
        Popup::Display(MODES.iter().position(|m| *m == Mode::of(cfg)).unwrap_or(0))
    }
    pub fn pads() -> Popup {
        Popup::Pads { held: Vec::new(), ready: false }
    }
    /// `back` : revenir ensuite à l'écran des touches.
    pub fn setup(pad: usize, keys: Vec<Key>, back: bool) -> Popup {
        Popup::Setup { pad, keys, map: Vec::new(), wait: None, ignored: Vec::new(), error: false, back }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Resume,
    Save,
    Load,
    Region,
    Disk,
    Display,
    Volume,
    Fullscreen,
    Tv,
    Multitap,
    ShowPads,
    Pads,
    Speedrun,
    Stats,
    Covers,
    Journal,
    Defect,
    Reset,
    Home,
    Quit,
}

const OPTIONS: [Item; 10] = [
    Item::Volume,
    Item::Fullscreen,
    Item::Tv,
    Item::Multitap,
    Item::ShowPads,
    Item::Pads,
    Item::Speedrun,
    Item::Covers,
    Item::Stats,
    Item::Journal,
];
const HOLD: f32 = 1.0;
/// Une commande tenue plus longtemps pendant le réglage n'est pas un doigt.
const STUCK: f32 = 3.0;

/// Une ligne de menu : nom, et valeur qui change avec gauche et droite.
fn draw_rows(g: &mut Gfx, clicks: &mut Vec<(R, Act)>, rows: &[(String, String)], at: usize, area: R, step: f32) {
    for (i, (label, value)) in rows.iter().enumerate() {
        let r = R::new(area.x, area.y + i as f32 * step, area.w, step - 5.0);
        let on = i == at;
        g.round(r, 5.0, if on { RED } else { WHITE });
        let ink = if on { WHITE } else { DARK };
        let y = r.cy() - 6.0;
        g.text(label, r.x + 16.0, y, 12.0, ink);
        let room = ((r.w - 48.0 - gfx::width(label, 12.0)) / 11.0).max(4.0) as usize;
        g.right(&cut(value, room), r.right() - 16.0, y + 0.5, 11.0, if on { WHITE } else { BAND });
        clicks.push((r, Act::Row(i)));
    }
}

impl App {
    // --- Lignes communes au menu de pause et aux options ---

    fn pause_items(&self) -> Vec<Item> {
        let console = self.session.as_ref().map(|s| s.console);
        let mut v = vec![Item::Resume, Item::Save, Item::Load];
        if console.is_some_and(Console::two_speeds) {
            v.push(Item::Region);
        }
        if self.session.as_ref().and_then(|s| s.game.nes()).is_some_and(|n| n.cart.mapper.disk_sides() > 0) {
            v.push(Item::Disk);
        }
        v.extend([Item::Display, Item::Volume]);
        if console == Some(Console::Nes) {
            v.push(Item::Multitap);
        }
        v.extend([Item::ShowPads, Item::Pads]);
        if self.run.is_some() {
            v.push(Item::Speedrun);
        }
        v.extend([Item::Stats, Item::Defect, Item::Reset, Item::Home, Item::Quit]);
        v
    }
    pub(crate) fn slot(&self) -> usize {
        self.cfg.get("emplacement").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, SLOTS)
    }

    fn row(&self, item: Item) -> (String, String) {
        let choice = |v: String| format!("‹ {v} ›");
        let s = self.session.as_ref();
        let slot = |app: &App| {
            let n = app.slot();
            choice(format!("{n} : {}", s.map(|s| s.slot_label(n)).unwrap_or_default()))
        };
        let (label, value) = match item {
            Item::Resume => (t("Reprendre", "Resume"), String::new()),
            Item::Save => (t("Enregistrer la partie", "Save"), slot(self)),
            Item::Load => (t("Charger la partie", "Load"), slot(self)),
            Item::Region => {
                let auto = s.map_or("", |s| hz(s.auto_region));
                let v = match s.and_then(|s| library::region_choice(&self.cfg, s.id)) {
                    None => format!("{} {auto}", t("auto :", "auto:")),
                    Some(Region::Ntsc) => "60 Hz".into(),
                    Some(_) => "50 Hz".into(),
                };
                (t("Vitesse", "Speed"), choice(v))
            }
            Item::Disk => {
                let side = s.and_then(|s| s.game.nes()).and_then(|n| n.cart.mapper.disk_side());
                let v = side.map_or(t("éjectée", "ejected").into(), |n| {
                    format!("{}, face {}", n / 2 + 1, if n % 2 == 0 { 'A' } else { 'B' })
                });
                (t("Disquette", "Disk"), choice(v))
            }
            Item::Display => (t("Affichage", "Display"), choice(mode_name(Mode::of(&self.cfg)).0.into())),
            Item::Volume => ("Volume", choice(format!("{} %", self.volume))),
            Item::Fullscreen => {
                (t("Plein écran", "Full screen"), yes_no(self.g.cv.window().fullscreen_state() != FullscreenType::Off).into())
            }
            Item::Tv => {
                (t("Écran à 120 ou 100 Hz selon le jeu", "120 or 100 Hz screen to match"), yes_no(self.cfg.flag("ecran_suit_le_jeu", true)).into())
            }
            Item::Multitap => ("Multitap", choice(self.multitap_name())),
            Item::ShowPads => (t("Manettes à l'écran", "Show gamepads"), yes_no(self.cfg.flag("manettes_ecran", false)).into()),
            Item::Pads => (t("Voir et régler les manettes", "Gamepads"), String::new()),
            Item::Speedrun => (t("Chrono speedrun", "Speedrun timer"), yes_no(self.cfg.flag("speedrun", false)).into()),
            Item::Stats => (t("Afficher les mesures", "Show statistics"), yes_no(self.stats).into()),
            Item::Covers => (t("Télécharger les jaquettes", "Download box art"), yes_no(self.cfg.flag("jaquettes_auto", true)).into()),
            Item::Journal => (t("Journal", "Log"), String::new()),
            Item::Defect => (t("Signaler un défaut", "Report a problem"), "F8".into()),
            Item::Reset => (t("Redémarrer le jeu", "Reset the game"), String::new()),
            Item::Home => (t("Accueil", "Home screen"), String::new()),
            Item::Quit => (t("Quitter Consoles Poypoy", "Quit Consoles Poypoy"), String::new()),
        };
        (label.to_string(), value)
    }
    fn multitap_name(&self) -> String {
        match self.cfg.get("multitap").unwrap_or("auto") {
            "non" => t("non, 2 joueurs", "off, 2 players").into(),
            "nes" => t("NES, 4 joueurs", "NES, 4 players").into(),
            "famicom" => t("Famicom, 4 joueurs", "Famicom, 4 players").into(),
            _ if self.session.is_none() => "auto".into(),
            _ if is_four(self.game_expansion) => t("auto : 4 joueurs", "auto: 4 players").into(),
            _ => t("auto : 2 joueurs", "auto: 2 players").into(),
        }
    }

    /// `dir` : 0 = validé, -1 / +1 = flèche gauche / droite.
    fn act(&mut self, item: Item, dir: i32) {
        let step = |v: usize, n: usize| (v as i32 + if dir == 0 { 1 } else { dir }).rem_euclid(n as i32) as usize;
        match item {
            Item::Save | Item::Load if dir != 0 => self.cfg.set("emplacement", step(self.slot() - 1, SLOTS) + 1),
            Item::Region => self.change_region(dir),
            Item::Disk => {
                let Some(nes) = self.session.as_mut().and_then(|s| s.game.nes_mut()) else { return };
                let m = &mut nes.cart.mapper;
                let n = m.disk_sides();
                let next = step(m.disk_side().unwrap_or(n), n + 1);
                m.set_disk_side((next < n).then_some(next));
                log(format!("Disquette : {}", if next < n { format!("face {}", next + 1) } else { "éjectée".into() }));
            }
            Item::Display => {
                let at = MODES.iter().position(|m| *m == Mode::of(&self.cfg)).unwrap_or(0);
                self.cfg.set("affichage", MODES[step(at, MODES.len())].key());
            }
            Item::Volume => {
                let v = self.volume as i32 + if dir < 0 { -10 } else { 10 };
                self.volume = if dir == 0 && v > 100 { 0 } else { v.clamp(0, 100) as u32 };
                self.cfg.set("volume", self.volume);
            }
            Item::Fullscreen => self.toggle_fullscreen(),
            Item::Tv => {
                self.cfg.set_flag("ecran_suit_le_jeu", !self.cfg.flag("ecran_suit_le_jeu", true));
                // Repose la question pour les fréquences cachées par Windows.
                for hz in [100, 120] {
                    self.cfg.remove(&format!("ecran_cache_{hz}hz"));
                }
            }
            Item::Multitap => {
                const KEYS: [&str; 4] = ["auto", "non", "nes", "famicom"];
                let at = KEYS.iter().position(|k| self.cfg.get("multitap") == Some(k)).unwrap_or(0);
                self.cfg.set("multitap", KEYS[step(at, KEYS.len())]);
                self.apply_multitap();
            }
            Item::ShowPads => self.cfg.set_flag("manettes_ecran", !self.cfg.flag("manettes_ecran", false)),
            Item::Speedrun => self.toggle_speedrun(),
            Item::Stats => self.toggle_stats(),
            Item::Covers => {
                self.cfg.set_flag("jaquettes_auto", !self.cfg.flag("jaquettes_auto", true));
                self.start_downloads();
            }
            _ if dir != 0 => {}
            Item::Resume => self.resume(),
            Item::Save => {
                self.save_slot(self.slot());
                self.resume();
            }
            Item::Load => {
                if self.load_slot(self.slot()) {
                    self.resume();
                }
            }
            Item::Pads => self.popup = Some(Popup::pads()),
            Item::Journal => self.popup = Some(Popup::Journal(None)),
            Item::Defect => self.report_defect(),
            Item::Reset => {
                self.flush();
                if let Some(Err(e)) = self.session.as_mut().map(|s| s.restart(&self.cfg)) {
                    return self.game_stopped(e);
                }
                if let Some(r) = &mut self.run {
                    r.reset();
                }
                log("Jeu redémarré");
                self.resume();
            }
            Item::Home => self.go_home(),
            Item::Quit => self.quit = true,
        }
    }
    fn change_region(&mut self, dir: i32) {
        let Some(s) = &mut self.session else { return };
        // Automatique, puis 60 Hz, puis 50 Hz.
        let now = match library::region_choice(&self.cfg, s.id) {
            None => 0,
            Some(Region::Ntsc) => 1,
            Some(_) => 2,
        };
        let key = format!("region.{:08X}", s.id);
        let r = match (now + if dir < 0 { 2 } else { 1 }) % 3 {
            0 => {
                self.cfg.remove(&key);
                s.auto_region
            }
            1 => {
                self.cfg.set(&key, "60");
                Region::Ntsc
            }
            _ => {
                self.cfg.set(&key, "50");
                Region::Pal
            }
        };
        log(format!("Vitesse : {}", hz(r)));
        match s.game.nes_mut() {
            Some(n) => n.set_region(r),
            // Ces consoles lisent leur vitesse à l'allumage.
            None => self.say(t("Choisis « Redémarrer le jeu » pour appliquer", "Pick \"Reset the game\" to apply")),
        }
    }

    // --- Commandes ---

    pub(crate) fn pause_nav(&mut self, n: Nav) {
        let items = self.pause_items();
        let at = self.pause_sel.min(items.len() - 1);
        match n {
            Nav::Up => self.pause_sel = (at + items.len() - 1) % items.len(),
            Nav::Down => self.pause_sel = (at + 1) % items.len(),
            Nav::Left => self.act(items[at], -1),
            Nav::Right => self.act(items[at], 1),
            Nav::Ok => self.act(items[at], 0),
            Nav::Back => self.resume(),
            Nav::Select | Nav::Favourite => {}
        }
    }
    pub(crate) fn popup_nav(&mut self, n: Nav) {
        match &mut self.popup {
            Some(Popup::Display(at)) => match n {
                Nav::Up => *at = (*at + MODES.len()) % (MODES.len() + 1),
                Nav::Down => *at = (*at + 1) % (MODES.len() + 1),
                Nav::Back => self.popup = None,
                Nav::Ok if *at == MODES.len() => self.cfg.set_flag("cadre", !self.cfg.flag("cadre", true)),
                Nav::Ok => {
                    self.cfg.set("affichage", MODES[*at].key());
                    self.popup = None;
                }
                _ => {}
            },
            Some(Popup::Options(at)) => {
                let item = OPTIONS[*at];
                match n {
                    Nav::Up => *at = (*at + OPTIONS.len() - 1) % OPTIONS.len(),
                    Nav::Down => *at = (*at + 1) % OPTIONS.len(),
                    Nav::Left => self.act(item, -1),
                    Nav::Right => self.act(item, 1),
                    Nav::Ok => self.act(item, 0),
                    Nav::Back => self.popup = None,
                    Nav::Select | Nav::Favourite => {}
                }
            }
            Some(Popup::Journal(top)) => {
                let page = 8;
                let end = journal::len().saturating_sub(page);
                let now = top.unwrap_or(end);
                match n {
                    Nav::Up => *top = Some(now.saturating_sub(page)),
                    Nav::Down => *top = (now + page < end).then_some(now + page),
                    Nav::Left => *top = Some(0),
                    Nav::Right => *top = None,
                    Nav::Ok => self.menu_click(Act::CopyLog),
                    Nav::Select => self.menu_click(Act::CopyPrevious),
                    Nav::Back => self.popup = None,
                    Nav::Favourite => {}
                }
            }
            Some(Popup::Folders(at)) => {
                let rows = self.home.folders.len() + 2;
                let now = (*at).min(rows - 1);
                match n {
                    Nav::Up => *at = (now + rows - 1) % rows,
                    Nav::Down => *at = (now + 1) % rows,
                    Nav::Ok if now < rows - 2 => self.remove_folder(now),
                    Nav::Ok if now == rows - 2 => self.ask_folder(),
                    Nav::Ok => {
                        self.popup = None;
                        self.read_folders();
                    }
                    Nav::Back => self.popup = None,
                    _ => {}
                }
            }
            Some(Popup::Screen { .. }) => match n {
                Nav::Ok => self.screen_answer(true),
                Nav::Back => self.screen_answer(false),
                _ => {}
            },
            Some(Popup::Pads { .. }) if n == Nav::Back => self.popup = None,
            Some(Popup::Setup { pad, back, .. }) if n == Nav::Back => {
                self.popup = back.then_some(Popup::Keys { pad: *pad, at: 0, lit: u32::MAX });
            }
            Some(Popup::Keys { pad, at, .. }) => {
                let Some(p) = self.input.pads.get(*pad) else { return self.popup = Some(Popup::pads()) };
                let (i, keys) = (*pad, p.keys());
                let rows = keys.len() + 2;
                match n {
                    Nav::Up => *at = (*at + rows - 1) % rows,
                    Nav::Down => *at = (*at + 1) % rows,
                    Nav::Back => self.popup = Some(Popup::pads()),
                    Nav::Left | Nav::Right | Nav::Ok if *at < keys.len() => {
                        let k = keys[*at];
                        let role = p.role(k).step(if n == Nav::Left { -1 } else { 1 }, p.layout());
                        self.input.set_role(i, k, role, &mut self.cfg);
                    }
                    Nav::Ok if *at == keys.len() => {
                        self.input.reset_keys(i, &mut self.cfg);
                        self.say(t("Touches remises comme au début", "Buttons back to default"));
                    }
                    Nav::Ok => self.open_setup(i, true),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    pub(crate) fn menu_click(&mut self, a: Act) {
        match a {
            Act::Row(i) => {
                match &mut self.popup {
                    Some(Popup::Display(at) | Popup::Options(at) | Popup::Folders(at) | Popup::Keys { at, .. }) => *at = i,
                    None => self.pause_sel = i,
                    _ => {}
                }
                self.nav(Nav::Ok);
            }
            Act::PadPlayer(i) if i < self.input.pads.len() => self.input.next_player(i),
            Act::PadModel(i) if i < self.input.pads.len() => self.input.next_model(i, &mut self.cfg),
            Act::PadScheme(i) if i < self.input.pads.len() => {
                if self.input.pads[i].layout().has_schemes() {
                    self.input.next_scheme(i, &mut self.cfg);
                } else {
                    self.menu_click(Act::PadSetup(i));
                }
            }
            Act::PadSetup(i) if i < self.input.pads.len() => {
                // Les touches d'une manette inconnue sont d'abord à montrer une par une.
                if self.input.pads[i].known() {
                    self.popup = Some(Popup::Keys { pad: i, at: 0, lit: u32::MAX });
                } else {
                    self.open_setup(i, true);
                }
            }
            Act::Multitap => self.act(Item::Multitap, 0),
            Act::Skip => {
                if let Some(Popup::Setup { map, .. }) = &mut self.popup {
                    if map.len() >= REQUIRED {
                        map.push(None);
                    }
                }
            }
            Act::CopyLog => self.copy(Some(journal::text())),
            Act::CopyPrevious => self.copy(journal::previous()),
            Act::OpenLogs => {
                if let Some(d) = journal::folder() {
                    let tool = if cfg!(windows) { "explorer" } else { "xdg-open" };
                    let _ = std::process::Command::new(tool).arg(d).spawn();
                }
            }
            _ => {}
        }
    }
    fn copy(&mut self, text: Option<String>) {
        let done = text.is_some_and(|x| self.clipboard.set_clipboard_text(&x).is_ok());
        self.say(if done {
            t("Copié : colle-le dans la conversation", "Copied: paste it in the chat")
        } else {
            t("Rien à copier", "Nothing to copy")
        });
    }

    // --- Manettes ---

    /// Sur cet écran un appui court ne fait qu'allumer le bouton ; un appui d'une seconde agit.
    pub(crate) fn pads_step(&mut self) {
        let Some(Popup::Pads { held, ready }) = &mut self.popup else { return };
        let mut now = Vec::new();
        for p in &self.input.pads {
            let one = KEYS.into_iter().find(|k| p.lit == k.bit());
            let since = held.iter().find(|h| h.0 == p.id() && h.1 == one).map_or(Instant::now(), |h| h.2);
            now.push((p.id(), one, since));
        }
        *held = now;
        // Le bouton qui a ouvert l'écran ne compte pas.
        if !*ready {
            *ready = self.held == 0;
            held.iter_mut().for_each(|h| h.2 = Instant::now());
            return;
        }
        let due = held.iter().position(|h| h.1.is_some() && h.2.elapsed().as_secs_f32() >= HOLD);
        let Some(i) = due else { return };
        let key = held[i].1;
        held[i].2 = Instant::now();
        match key {
            Some(Key::Select) => self.input.next_player(i),
            Some(Key::Right) => self.input.next_model(i, &mut self.cfg),
            Some(Key::Left) => self.menu_click(Act::PadScheme(i)),
            Some(Key::East) => self.act(Item::Multitap, 0),
            Some(Key::Start) => self.menu_click(Act::PadSetup(i)),
            Some(Key::South | Key::Home) => self.popup = None,
            _ => {}
        }
    }

    pub(crate) fn open_setup(&mut self, i: usize, back: bool) {
        log(format!("Réglage de la manette : {}", self.input.pads[i].name()));
        self.popup = Some(Popup::setup(i, self.input.pads[i].keys(), back));
        // Le bouton qui a ouvert l'écran n'est pas une réponse.
        if let Some(Popup::Setup { wait, .. }) = &mut self.popup {
            *wait = self.input.pads[i].any(&[]).map(|r| (r, Instant::now()));
        }
    }
    pub(crate) fn setup_step(&mut self) {
        let Some(Popup::Setup { pad, keys, map, wait, ignored, error, back }) = &mut self.popup else { return };
        let Some(p) = self.input.pads.get(*pad) else {
            self.popup = None;
            return;
        };
        ignored.retain(|r| p.held(*r));
        let now = p.any(ignored);
        match (*wait, now) {
            (Some((r, since)), _) if p.held(r) && !ignored.contains(&r) => {
                if since.elapsed().as_secs_f32() > STUCK {
                    log(format!("Réglage : {} ne se relâche pas, je l'ignore", r.encode()));
                    ignored.push(r);
                    *wait = None;
                }
            }
            (_, None) => *wait = None,
            // Une autre commande a suivi sans temps mort : on attend que tout soit relâché.
            (Some(_), Some(r)) => *wait = Some((r, Instant::now())),
            (None, Some(r)) => {
                *wait = Some((r, Instant::now()));
                if !map.contains(&Some(r)) {
                    map.push(Some(r));
                    *error = false;
                } else if map.len() >= REQUIRED {
                    map.push(None); // un bouton déjà réglé veut dire « ma manette n'a pas celui-là »
                } else {
                    *error = true;
                }
            }
        }
        if map.len() == keys.len() {
            let map = keys.iter().zip(map).filter_map(|(k, r)| Some((*k, (*r)?))).collect();
            let (i, back) = (*pad, *back);
            self.input.customize(i, map, &mut self.cfg);
            let player = self.input.pads[i].player + 1;
            self.say(format!("{} {player}", t("Manette prête, joueur", "Gamepad ready, player")));
            self.popup = back.then_some(Popup::Keys { pad: i, at: 0, lit: u32::MAX });
        }
    }

    /// Sur l'écran des touches, appuyer sur une touche la montre dans la liste. La croix, le
    /// stick gauche, A et B y servent à se déplacer. Rend vrai si l'appui est déjà traité.
    pub(crate) fn keys_step(&mut self) -> bool {
        let Some(Popup::Keys { pad, at, lit }) = &mut self.popup else { return false };
        let Some(p) = self.input.pads.get(*pad) else {
            self.popup = Some(Popup::pads());
            return true;
        };
        let pressed = p.lit & !*lit;
        *lit = p.lit;
        const MOVE: [Key; 10] = [
            Key::Up, Key::Down, Key::Left, Key::Right, Key::East, Key::South, Key::LUp, Key::LDown, Key::LLeft, Key::LRight,
        ];
        let row = p.keys().iter().position(|k| pressed & k.bit() != 0 && !MOVE.contains(k));
        if let Some(row) = row {
            *at = row;
        }
        // Tant qu'une de ces touches est tenue, elle ne commande pas le menu.
        KEYS.iter().any(|k| p.lit & k.bit() != 0 && !MOVE.contains(k))
    }

    // --- Dessin ---

    fn veil(&mut self) -> (f32, f32) {
        let (w, h) = self.g.ui_view();
        self.g.fill(R::new(0.0, 0.0, w, h), VEIL);
        self.clicks.clear();
        self.clicks.push((R::new(0.0, 0.0, w, h), Act::Close));
        (w, h)
    }
    fn window(&mut self, r: R, title: &str) {
        self.g.round(r, 8.0, BODY);
        self.g.center(title, r.cx(), r.y + 22.0, 17.0, RED);
        self.clicks.push((r, Act::None));
    }
    fn button(&mut self, label: &str, r: R, on: bool, a: Act) {
        self.g.round(r, 6.0, if on { RED } else { WHITE });
        self.g.center(label, r.cx(), r.cy() - 5.0, 11.0, if on { WHITE } else { DARK });
        self.clicks.push((r, a));
    }

    pub(crate) fn draw_pause(&mut self) {
        let rows: Vec<_> = self.pause_items().iter().map(|i| self.row(*i)).collect();
        let Some(s) = &self.session else { return };
        let title = cut(&s.title, 34);
        let from = format!("{} {}", t("d'après :", "from:"), s.region_source);
        let info = match s.console {
            Console::Nes => format!("{}, {from}, circuit {}", hz(s.auto_region), s.mapper),
            c if c.two_speeds() => format!("{}, {}, {from}", c.name(), hz(s.game.region())),
            c => c.name().to_string(),
        };
        let info = info + if s.patch.is_some() { ", patch" } else { "" };
        let (w, h) = self.veil();
        const STEP: f32 = 34.0;
        let r = R::new(0.0, 0.0, w, h - 58.0).center(620.0, rows.len() as f32 * STEP + 88.0);
        self.window(r, &title);
        self.g.center(&cut(&info, 60), r.cx(), r.y + 50.0, 9.0, BAND);
        let at = self.pause_sel.min(rows.len() - 1);
        draw_rows(&mut self.g, &mut self.clicks, &rows, at, R::new(r.x + 24.0, r.y + 72.0, r.w - 48.0, 0.0), STEP);
        let hints = [("A", t("Choisir", "Select"), Nav::Ok), ("B", t("Reprendre", "Resume"), Nav::Back)];
        self.draw_hints(w, h, &hints);
    }

    pub(crate) fn draw_popup(&mut self) {
        let (w, h) = self.veil();
        let screen = R::new(0.0, 0.0, w, h - 58.0);
        let choose = [("A", t("Choisir", "Select"), Nav::Ok), ("B", t("Retour", "Back"), Nav::Back)];
        match self.popup {
            Some(Popup::Display(at)) => {
                let r = screen.center(520.0, 460.0);
                self.window(r, t("AFFICHAGE", "DISPLAY"));
                let frame = self.cfg.flag("cadre", true);
                for i in 0..=MODES.len() {
                    let last = i == MODES.len();
                    let (name, info) = match MODES.get(i) {
                        Some(m) => mode_name(*m),
                        None => (t("CADRE SUR LES CÔTÉS", "SIDE FRAME"), if frame { t("Activé", "Enabled") } else { t("Désactivé", "Disabled") }),
                    };
                    let active = if last { frame } else { MODES[i] == Mode::of(&self.cfg) };
                    let item = R::new(r.x + 24.0, r.y + 58.0 + i as f32 * 76.0 + if last { 12.0 } else { 0.0 }, r.w - 48.0, 66.0);
                    let on = i == at;
                    let (ink, back) = if on { (WHITE, RED) } else { (DARK, WHITE) };
                    self.g.round(item, 6.0, back);
                    let mark = R::new(item.x + 20.0, item.cy() - 9.0, 18.0, 18.0);
                    self.g.fill(mark, ink);
                    if !active {
                        self.g.fill(mark.inflate(-4.0), back);
                    }
                    self.g.text(name, item.x + 58.0, item.y + 15.0, 15.0, ink);
                    self.g.text(info, item.x + 58.0, item.y + 41.0, 11.0, if on { WHITE } else { BAND });
                    self.clicks.push((item, Act::Row(i)));
                }
                self.draw_hints(w, h, &choose);
            }
            Some(Popup::Options(at)) => {
                let rows: Vec<_> = OPTIONS.iter().map(|i| self.row(*i)).collect();
                let r = screen.center(620.0, rows.len() as f32 * 44.0 + 78.0);
                self.window(r, "OPTIONS");
                draw_rows(&mut self.g, &mut self.clicks, &rows, at, R::new(r.x + 24.0, r.y + 58.0, r.w - 48.0, 0.0), 44.0);
                self.draw_hints(w, h, &choose);
            }
            Some(Popup::Screen { hz, until, .. }) => {
                let r = screen.center(640.0, 260.0);
                self.window(r, &format!("{} {hz} Hz", t("ÉCRAN À", "SCREEN AT")));
                let left = until.saturating_duration_since(Instant::now()).as_secs() + 1;
                self.g.center(t("L'image est nette et complète ?", "Is the picture sharp and complete?"), r.cx(), r.y + 90.0, 15.0, DARK);
                let back = t("Sans réponse, l'ancien réglage revient dans", "Without an answer, the old setting returns in");
                self.g.center(&format!("{back} {left} s"), r.cx(), r.y + 126.0, 11.0, BAND);
                let y = r.bottom() - 70.0;
                self.button(t("A : Oui, garder", "A: Yes, keep"), R::new(r.cx() - 250.0, y, 240.0, 42.0), true, Act::Nav(Nav::Ok));
                self.button(t("B : Non", "B: No"), R::new(r.cx() + 10.0, y, 240.0, 42.0), false, Act::Nav(Nav::Back));
            }
            Some(Popup::Folders(at)) => {
                let folders = self.home.folders.iter().map(|d| (tail(&d.to_string_lossy(), 46), t("Retirer", "Remove").to_string()));
                let mut rows: Vec<_> = folders.collect();
                rows.push((t("Ajouter un dossier", "Add a folder").into(), String::new()));
                rows.push((t("Relire les dossiers", "Read the folders again").into(), String::new()));
                let r = screen.center(860.0, rows.len() as f32 * 44.0 + 124.0);
                self.window(r, t("DOSSIERS DE JEUX", "GAME FOLDERS"));
                self.g.center(t("Les sous-dossiers comptent aussi. Aucun fichier n'est effacé.", "Subfolders count too. No file is ever deleted."), r.cx(), r.y + 56.0, 10.0, BAND);
                draw_rows(&mut self.g, &mut self.clicks, &rows, at.min(rows.len() - 1), R::new(r.x + 24.0, r.y + 84.0, r.w - 48.0, 0.0), 44.0);
                self.draw_hints(w, h, &choose);
            }
            Some(Popup::Pads { .. }) => self.draw_pads(w, h),
            Some(Popup::Setup { .. }) => self.draw_setup(w, h),
            Some(Popup::Keys { pad, at, .. }) => self.draw_keys(w, h, pad, at),
            Some(Popup::Journal(top)) => self.draw_journal(w, h, top),
            None => {}
        }
        if self.screen == Screen::Playing {
            self.popup = None;
        }
    }

    /// Les manettes branchées, une par carte, comme dans 1 Up Controllers.
    fn draw_pads(&mut self, w: f32, h: f32) {
        let r = R::new(0.0, 0.0, w, h - 58.0).center(900.0, 628.0);
        self.window(r, t("MANETTES", "GAMEPADS"));
        let label = format!("Multitap {}", self.multitap_name());
        let bw = gfx::width(&label, 11.0) + 30.0;
        self.button(&label, R::new(r.cx() - bw / 2.0, r.y + 50.0, bw, 30.0), false, Act::Multitap);

        let mut order: Vec<usize> = (0..self.input.pads.len()).collect();
        order.sort_by_key(|i| self.input.pads[*i].player);
        order.truncate(4);
        let wide = order.len() <= 1;
        let (cw, ch) = if wide { (560.0, 440.0) } else { (420.0, 262.0) };
        for (n, i) in order.iter().copied().enumerate() {
            let c = if wide {
                R::new(r.cx() - cw / 2.0, r.y + 96.0, cw, ch)
            } else {
                R::new(r.x + 24.0 + (n % 2) as f32 * (cw + 12.0), r.y + 90.0 + (n / 2) as f32 * (ch + 8.0), cw, ch)
            };
            self.draw_pad_card(i, c);
        }
        if order.is_empty() {
            let text = [
                t("Aucune manette connectée", "No gamepad connected"),
                t("En USB : branche-la, elle apparaît toute seule.", "USB: plug it in, it shows up by itself."),
                t("Sans fil : couple-la dans 1 Up Controllers ou Windows.", "Wireless: pair it in 1 Up Controllers or Windows."),
                t("Le clavier joue avec le joueur 1.", "The keyboard plays as player 1."),
            ];
            for (i, l) in text.iter().enumerate() {
                self.g.center(l, r.cx(), r.y + 270.0 + i as f32 * 34.0, if i == 0 { 15.0 } else { 11.0 }, if i == 0 { DARK } else { BAND });
            }
        }

        if let Some(p) = self.input.copies.first().filter(|_| order.len() <= 2) {
            let text = format!("{} {}", t("Copie virtuelle ignorée :", "Virtual copy ignored:"), p.name());
            self.g.center(&cut(&text, 80), r.cx(), r.bottom() - 40.0, 10.0, BAND);
        }

        // Un appui court essaie le bouton, un appui long agit : tout est faisable à la manette.
        self.g.fill(R::new(0.0, h - 58.0, w, 58.0), DARK);
        let hold = t("Garde appuyé 1 s", "Hold for 1 s");
        let hints = [
            ("SELECT", t("Joueur", "Player")),
            ("START", t("Touches", "Buttons")),
            ("←", t("Saut et course", "Jump and run")),
            ("→", "Image"),
            ("A", "Multitap"),
            ("B", t("Retour", "Back")),
        ];
        let size = 10.0;
        let pill = |b: &str| if b.chars().count() == 1 { 24.0 } else { gfx::width(b, size) + 18.0 };
        let total = gfx::width(hold, size) + hints.iter().map(|(b, l)| pill(b) + 28.0 + gfx::width(l, size)).sum::<f32>();
        let mut x = (w - total) / 2.0;
        self.g.text(hold, x, h - 34.0, size, LIT);
        x += gfx::width(hold, size) + 22.0;
        for (b, l) in hints {
            let p = R::new(x, h - 41.0, pill(b), 24.0);
            self.g.round(p, 12.0, if b == "A" || b == "B" { RED } else { PANEL });
            self.g.center(b, p.cx(), h - 34.0, size, WHITE);
            self.g.text(l, p.right() + 6.0, h - 34.0, size, WHITE);
            let end = p.right() + 6.0 + gfx::width(l, size);
            if b == "B" {
                self.clicks.push((R::new(x, h - 58.0, end - x, 58.0), Act::Close));
            }
            x = end + 22.0;
        }
    }

    fn draw_pad_card(&mut self, i: usize, c: R) {
        let p = &self.input.pads[i];
        let (player, model, lit, power) = (p.player, p.model, p.lit, p.power());
        let scheme = p.scheme_text();
        let name = cut(&p.name(), ((c.w - 32.0) / 10.0) as usize);
        let auto = p.model == p.auto_model;
        let four = self.session.as_ref().map(|s| s.game.nes().is_some_and(|n| is_four(n.expansion)));
        let progress = match &self.popup {
            Some(Popup::Pads { held, ready: true }) => held
                .get(i)
                .filter(|h| matches!(h.1, Some(Key::Select | Key::Start | Key::Left | Key::Right | Key::East | Key::South)))
                .map_or(0.0, |h| ((h.2.elapsed().as_secs_f32() - 0.2) / (HOLD - 0.2)).clamp(0.0, 1.0)),
            _ => 0.0,
        };
        self.g.round(c, 8.0, WHITE);

        // Numéro de joueur, et ses quatre voyants comme sur la manette.
        let head = R::new(c.x + 12.0, c.y + 12.0, 128.0, 28.0);
        self.button(&format!("{} {}", t("JOUEUR", "PLAYER"), player + 1), head, true, Act::PadPlayer(i));
        for n in 0..4 {
            let led = R::new(head.right() + 14.0 + n as f32 * 18.0, head.cy() - 5.0, 10.0, 10.0);
            self.g.fill(led, if n <= player { 0xFF43_B049 } else { BACK });
        }
        let br = R::new(c.right() - 100.0, c.y + 12.0, 88.0, 28.0);
        self.g.round(br, 6.0, BODY);
        self.g.center(t("TOUCHES", "BUTTONS"), br.cx(), br.cy() - 5.0, 10.0, DARK);
        self.clicks.push((br, Act::PadSetup(i)));

        self.g.text(&name, c.x + 14.0, c.y + 52.0, 10.0, DARK);
        let mut info = power.to_string();
        if four == Some(false) && player >= 2 {
            info = format!("{} {}", t("Sans multitap : joue avec le joueur", "No multitap: plays as player"), player % 2 + 1);
        }
        self.g.text(&info, c.x + 14.0, c.y + 68.0, 9.0, BAND);

        // Quels boutons sautent et courent : un clic, ou gauche tenu, change.
        let line = R::new(c.x + 12.0, c.y + 82.0, c.w - 24.0, 22.0);
        self.g.round(line, 5.0, BODY);
        self.g.center(&cut(&scheme, (line.w / 9.0) as usize), line.cx(), line.cy() - 4.5, 9.0, DARK);
        self.clicks.push((line, Act::PadScheme(i)));

        let art = R::new(c.x + 16.0, c.y + 110.0, c.w - 32.0, c.h - 156.0);
        self.pads.draw(&mut self.g, model, lit, art);
        self.clicks.push((art, Act::PadModel(i)));

        let pressed = model.pressed(lit);
        if pressed.is_empty() {
            let which = if auto { "" } else { t(" (choisie)", " (chosen)") };
            self.g.center(&format!("Image : {}{which}", model.name()), c.cx(), c.bottom() - 32.0, 9.0, BAND);
        } else {
            let text = format!("{} {pressed}", t("Tu appuies sur :", "You press:"));
            self.g.center(&cut(&text, (c.w / 11.0) as usize), c.cx(), c.bottom() - 33.0, 11.0, RED);
        }
        if progress > 0.0 {
            self.g.fill(R::new(c.x + 16.0, c.bottom() - 12.0, (c.w - 32.0) * progress, 5.0), RED);
        }
    }

    fn draw_setup(&mut self, w: f32, h: f32) {
        let Some(Popup::Setup { pad, keys, map, error, .. }) = &self.popup else { return };
        let (pad, total, error) = (*pad, keys.len(), *error);
        let step = map.len().min(total - 1);
        let key = keys[step];
        let Some(p) = self.input.pads.get(pad) else { return };
        let (model, player, name) = (p.model, p.player, cut(&p.name(), 50));
        let r = R::new(0.0, 0.0, w, h).center(600.0, 520.0);
        self.window(r, t("RÉGLER LA MANETTE", "GAMEPAD SETUP"));
        self.g.center(&format!("{} {}  {name}", t("Joueur", "Player"), player + 1), r.cx(), r.y + 54.0, 10.0, BAND);

        // La manette, avec le bouton demandé allumé.
        let art = R::new(r.x + 70.0, r.y + 84.0, r.w - 140.0, 230.0);
        self.g.round(art.inflate(10.0), 6.0, BODY_SHADE);
        self.pads.draw(&mut self.g, model, key.bit(), art);

        let what = if key as u32 >= Key::LUp as u32 { t("Pousse", "Push") } else { t("Appuie sur", "Press") };
        self.g.center(&format!("{what} ({}/{total}) :", step + 1), r.cx(), r.y + 342.0, 13.0, DARK);
        let ask = match key {
            Key::Home => t("ACCUEIL", "HOME").to_string(),
            k => model.label(k).to_uppercase(),
        };
        self.g.center(&ask, r.cx(), r.y + 370.0, if ask.len() > 20 { 18.0 } else { 24.0 }, RED);
        let skip = step >= REQUIRED;
        let info = if error {
            t("Ce bouton est déjà pris", "This button is already used")
        } else if skip {
            t("Elle n'y est pas ? Appuie sur la croix", "Not there? Press the D-pad")
        } else {
            ""
        };
        self.g.center(info, r.cx(), r.y + 414.0, 12.0, DARK);
        let y = r.bottom() - 60.0;
        self.button(t("Annuler", "Cancel"), R::new(r.cx() - if skip { 190.0 } else { 90.0 }, y, 180.0, 38.0), false, Act::Close);
        if skip {
            self.button(t("Passer", "Skip"), R::new(r.cx() + 10.0, y, 180.0, 38.0), false, Act::Skip);
        }
    }

    /// Rôle de chaque touche : la manette à gauche, la liste à droite.
    fn draw_keys(&mut self, w: f32, h: f32, pad: usize, at: usize) {
        const STEP: f32 = 34.0;
        let Some(p) = self.input.pads.get(pad) else { return };
        let (keys, model, lit, name, player, layout) = (p.keys(), p.model, p.lit, p.name(), p.player + 1, p.layout());
        let mut rows: Vec<(String, String)> =
            keys.iter().map(|k| (model.label(*k).to_string(), format!("‹ {} ›", p.role(*k).name()))).collect();
        rows.push((t("Remettre comme au début", "Back to default").into(), String::new()));
        rows.push((t("Montrer les touches une par une", "Show the buttons one by one").into(), String::new()));

        let r = R::new(0.0, 0.0, w, h - 58.0).center(1000.0f32.min(w - 24.0), 628.0);
        self.window(r, t("RÉGLER LES TOUCHES", "BUTTON SETUP"));
        let who = format!("{} {player}  {}, {}", t("Joueur", "Player"), cut(&name, 40), t("touches pour : ", "buttons for: "));
        self.g.center(&format!("{who}{}", layout.name()), r.cx(), r.y + 50.0, 10.0, BAND);

        let left = R::new(r.x + 20.0, r.y + 78.0, r.w * 0.42, r.h - 98.0);
        self.g.round(left, 8.0, WHITE);
        let art = R::new(left.x + 14.0, left.y + 20.0, left.w - 28.0, left.h * 0.55);
        // La touche choisie clignote, celles qu'on tient restent allumées.
        let blink = self.blink.elapsed().as_millis() / 350 % 2 == 0;
        let chosen = keys.get(at).filter(|_| blink).map_or(0, |k| k.bit());
        self.pads.draw(&mut self.g, model, lit | chosen, art);
        let help = t(
            "Appuie sur L, R, un stick... pour trouver la touche dans la liste. Gauche et droite changent ce qu'elle fait.",
            "Press L, R, a stick... to find it in the list. Left and right change what it does.",
        );
        for (i, l) in gfx::wrap(help, ((left.w - 28.0) / 10.0) as usize, 6).iter().enumerate() {
            self.g.center(l, left.cx(), left.bottom() - 150.0 + i as f32 * 20.0, 10.0, DARK);
        }

        let list = R::new(left.right() + 16.0, left.y, r.right() - left.right() - 36.0, left.h);
        let room = (list.h / STEP) as usize;
        let first = at.saturating_sub(room / 2).min(rows.len().saturating_sub(room));
        let shown = &rows[first..rows.len().min(first + room)];
        let mut clicks = Vec::new();
        draw_rows(&mut self.g, &mut clicks, shown, at - first, list, STEP);
        self.clicks.extend(clicks.into_iter().map(|(r, a)| (r, if let Act::Row(i) = a { Act::Row(i + first) } else { a })));
        let hints = [
            ("↑↓", t("Touche", "Button"), Nav::Down),
            ("←→", t("Changer", "Change"), Nav::Right),
            ("B", t("Retour", "Back"), Nav::Back),
        ];
        self.draw_hints(w, h, &hints);
    }

    fn draw_journal(&mut self, w: f32, h: f32, top: Option<usize>) {
        const SIZE: f32 = 9.0;
        const LINE: f32 = 15.0;
        let r = R::new(20.0, 16.0, w - 40.0, h - 58.0 - 32.0);
        self.window(r, t("JOURNAL", "LOG"));
        let text = R::new(r.x + 16.0, r.y + 52.0, r.w - 32.0, r.h - 112.0);
        self.g.round(text, 5.0, SLOT);
        let room = ((text.h - 16.0) / LINE) as usize;
        let max = ((text.w - 20.0) / SIZE) as usize;
        // Lignes longues coupées ; sans choix du joueur, on montre la fin.
        let fold = |lines: Vec<String>| -> Vec<(String, bool)> {
            lines
                .iter()
                .flat_map(|l| {
                    let parts = gfx::wrap(l, max, 6);
                    parts.into_iter().enumerate().map(|(i, p)| (if i > 0 { format!("  {p}") } else { p }, alarming(l)))
                })
                .collect()
        };
        let shown = match top {
            Some(at) => fold(journal::lines(at, room)),
            None => {
                let mut l = fold(journal::lines(journal::len().saturating_sub(room), room));
                l.split_off(l.len().saturating_sub(room))
            }
        };
        for (i, (l, bad)) in shown.iter().take(room).enumerate() {
            self.g.text(&cut(l, max), text.x + 10.0, text.y + 9.0 + i as f32 * LINE, SIZE, if *bad { LIT } else { WHITE });
        }
        let bw = (r.w - 32.0 - 24.0) / 3.0;
        let y = r.bottom() - 48.0;
        for (i, (label, a)) in [
            (t("Copier le journal", "Copy the log"), Act::CopyLog),
            (t("Copier celui d'avant", "Copy the previous one"), Act::CopyPrevious),
            (t("Ouvrir le dossier", "Open the folder"), Act::OpenLogs),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(label, R::new(r.x + 16.0 + i as f32 * (bw + 12.0), y, bw, 34.0), false, a);
        }
        let hints = [
            ("A", t("Copier", "Copy"), Nav::Ok),
            ("SELECT", t("Copier celui d'avant", "Copy previous"), Nav::Select),
            ("↑", t("Monter", "Up"), Nav::Up),
            ("↓", t("Descendre", "Down"), Nav::Down),
            ("B", t("Retour", "Back"), Nav::Back),
        ];
        self.draw_hints(w, h, &hints);
    }
}

/// Garde la fin d'un chemin trop long : c'est elle qui dit de quel dossier il s'agit.
fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    if n <= max { text.into() } else { format!("...{}", text.chars().skip(n + 3 - max).collect::<String>()) }
}

/// Lignes du journal à remarquer.
fn alarming(line: &str) -> bool {
    ["À-coup", "DÉFAUT", "PLANTAGE", "ABSENTE", "impossible", "Aucun son", "bloqué", "ne démarre pas", "illisible"]
        .iter()
        .any(|w| line.contains(w))
}

fn mode_name(m: Mode) -> (&'static str, &'static str) {
    match m {
        Mode::Crt => (t("FILTRE CRT", "CRT FILTER"), t("Comme une vieille télé", "Like an old TV")),
        Mode::Tv => ("4:3", t("Format télé d'origine", "Shape of the original TV")),
        Mode::GameMenu => (t("4:3 + MENU DU JEU", "4:3 + GAME MENU"), "Zelda 1, Mario 1, Mario 3"),
        Mode::Pixel => (t("PIXEL PARFAIT", "PIXEL PERFECT"), t("Pixels bien carrés", "Perfectly square pixels")),
    }
}
