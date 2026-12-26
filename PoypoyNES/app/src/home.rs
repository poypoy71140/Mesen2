//! Accueil façon Mini NES : choix de la console, puis jaquettes qui défilent, sauvegardes dessous, menu en haut.

use crate::covers::{self, Downloader, Progress, Wanted};
use crate::game::{Console, CONSOLES};
use crate::gfx::{self, cut, wrap, Gfx, BACK, BAND, BODY, BODY_SHADE, DARK, DOT, GRAY, PANEL, R, RED, SHADOW, SLOT, WHITE};
use crate::icons::{self, Icon};
use crate::journal::log;
use crate::lang::{self, t, yes_no};
use crate::library::{self, Entry, Found, STATES};
use crate::menus::Popup;
use crate::pads::Key;
use crate::shelves::{self, Favourites, Shelf};
use crate::{config, Act, App, Nav, Screen};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub const TOP: f32 = 100.0;
pub const BOTTOM: f32 = 58.0;
const PANEL_H: f32 = 218.0;
const SPACING: f32 = 226.0;
const LABELS: [u32; 6] = [0xFF2F_6DB5, 0xFF3C_8C4E, 0xFFB5_762A, 0xFF7A_4BA3, 0xFFB0_413E, 0xFF2B_8A8E];

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Menu,
    Consoles,
    Games,
    Saves,
}

#[derive(Clone, Copy, PartialEq)]
enum Entrance {
    Display,
    Pads,
    Options,
    Language,
    Folder,
    Open,
    Speedrun,
    Journal,
    Quit,
}
const MENU: [(Entrance, &Icon); 9] = [
    (Entrance::Display, &icons::DISPLAY),
    (Entrance::Pads, &icons::GAMEPAD),
    (Entrance::Options, &icons::OPTIONS),
    (Entrance::Language, &icons::LANGUAGE),
    (Entrance::Folder, &icons::FOLDER),
    (Entrance::Open, &icons::CARTRIDGE),
    (Entrance::Speedrun, &icons::STOPWATCH),
    (Entrance::Journal, &icons::JOURNAL),
    (Entrance::Quit, &icons::POWER),
];

pub struct Home {
    zone: Zone,
    /// Écran sous le menu : consoles ou jeux.
    under: Zone,
    /// Tous les jeux trouvés.
    library: Vec<Entry>,
    pub folders: Vec<PathBuf>,
    pub favourites: Favourites,
    /// Rayons qui ont des jeux, et celui qui est ouvert.
    shelves: Vec<Shelf>,
    shelf: usize,
    /// Jeux du rayon ouvert, dans l'ordre affiché.
    games: Vec<usize>,
    game: usize,
    menu: usize,
    slot: usize,
    /// Positions animées : défilement, et ouverture des sauvegardes (0 à 1).
    scroll: f32,
    shelf_scroll: f32,
    panel: f32,
    by_date: bool,
    /// Emplacement à remplacer si le joueur confirme.
    replace: Option<(usize, Instant)>,
    loading: Option<Receiver<Found>>,
    download: Option<Downloader>,
    status: String,
}

fn towards(v: &mut f32, target: f32, speed: f32) {
    *v += (target - *v) * (1.0 - (-speed).exp());
    if (target - *v).abs() < 0.002 {
        *v = target;
    }
}

impl Home {
    pub fn new() -> Self {
        Home {
            zone: Zone::Consoles,
            under: Zone::Consoles,
            library: Vec::new(),
            folders: Vec::new(),
            favourites: Favourites::default(),
            shelves: Vec::new(),
            shelf: 0,
            games: Vec::new(),
            game: 0,
            menu: 0,
            slot: 0,
            scroll: 0.0,
            shelf_scroll: 0.0,
            panel: 0.0,
            by_date: false,
            replace: None,
            loading: None,
            download: None,
            status: String::new(),
        }
    }
    fn selected(&self) -> Option<&Entry> {
        self.library.get(*self.games.get(self.game)?)
    }
    fn selected_mut(&mut self) -> Option<&mut Entry> {
        self.library.get_mut(*self.games.get(self.game)?)
    }
    fn at(&self, i: usize) -> &Entry {
        &self.library[self.games[i]]
    }
    fn shelf(&self) -> Shelf {
        self.shelves.get(self.shelf).copied().unwrap_or(Shelf::Of(Console::Nes))
    }
    /// Console du jeu ou du rayon choisi.
    pub fn console(&self) -> Option<Console> {
        match self.shelf() {
            Shelf::Of(c) => Some(c),
            Shelf::Favourites => self.selected().map(|g| g.console),
        }
    }
    /// Au retour d'un jeu, on se retrouve devant les jaquettes de sa console.
    pub fn show_games(&mut self, game: &Path) {
        let Some(console) = self.library.iter().find(|g| g.path == game).map(|g| g.console) else { return };
        (self.zone, self.under) = (Zone::Games, Zone::Games);
        if self.shelf() != Shelf::Favourites || self.selected().is_none_or(|g| g.path != game) {
            self.open_shelf(Shelf::Of(console));
        }
        if let Some(i) = self.games.iter().position(|i| self.library[*i].path == game) {
            self.game = i;
            self.scroll = i as f32;
        }
    }
    fn open_shelf(&mut self, shelf: Shelf) {
        self.shelf = self.shelves.iter().position(|s| *s == shelf).unwrap_or(0);
        self.shelf_scroll = self.shelf as f32;
        self.fill();
    }
    /// Remplit le rayon ouvert, en gardant le jeu choisi s'il y est toujours.
    fn fill(&mut self) {
        let keep = self.selected().map(|g| g.path.clone());
        let shelf = self.shelf();
        let old = self.game;
        self.games = (0..self.library.len()).filter(|i| self.on_shelf(shelf, *i)).collect();
        let lib = &self.library;
        self.games.sort_by_cached_key(|i| {
            let g = &lib[*i];
            (g.title.to_lowercase(), g.name.to_lowercase(), g.folder.to_lowercase())
        });
        if self.by_date {
            self.games.sort_by_key(|i| std::cmp::Reverse(lib[*i].saves.as_ref().and_then(|s| s.played)));
        }
        let same = self.games.iter().position(|i| Some(&lib[*i].path) == keep.as_ref());
        self.game = same.unwrap_or(old.min(self.games.len().saturating_sub(1)));
        self.scroll = self.game as f32;
    }
    fn on_shelf(&self, shelf: Shelf, i: usize) -> bool {
        match shelf {
            Shelf::Favourites => self.favourites.has(&self.library[i]),
            Shelf::Of(c) => self.library[i].console == c,
        }
    }
    fn count(&self, shelf: Shelf) -> usize {
        (0..self.library.len()).filter(|i| self.on_shelf(shelf, *i)).count()
    }
    /// Reçoit la liste complète ; les consoles sans jeu ne sont pas montrées.
    fn receive(&mut self, list: Vec<Entry>, shelf: Option<Shelf>) {
        self.library = list;
        let full = CONSOLES.into_iter().map(Shelf::Of).filter(|s| self.count(*s) > 0);
        self.shelves = full.chain([Shelf::Favourites]).collect();
        self.games.clear();
        self.open_shelf(shelf.unwrap_or(Shelf::Of(Console::Nes)));
    }
    /// Le jeu quitté vient peut-être d'écrire des sauvegardes.
    pub fn refresh_saves(&mut self) {
        for g in &mut self.library {
            if let Some(s) = &mut g.saves {
                s.refresh();
            }
        }
        if self.by_date {
            self.fill();
        }
    }
    pub fn jump(&mut self, letter: &str) {
        if self.zone == Zone::Consoles {
            return;
        }
        let n = self.games.len();
        let ok = |i: &usize| self.at(*i).title.to_lowercase().starts_with(letter);
        if let Some(i) = (self.game + 1..n).chain(0..n.min(self.game + 1)).find(ok) {
            self.game = i;
        }
    }
    /// La liste ne tourne en rond que si le même jeu ne se voit pas deux fois.
    fn loops(&self, width: f32) -> bool {
        self.games.len() as f32 >= (width / SPACING).ceil() + 3.0
    }
}

impl App {
    // --- Dossier et jaquettes ---

    pub(crate) fn find_folder(&mut self) {
        self.home.by_date = self.cfg.flag("tri_date", false);
        // Un dossier absent reste dans la liste : c'est peut-être un disque externe débranché.
        self.home.folders = (0..MAX_FOLDERS).filter_map(|i| self.cfg.get(&folder_key(i))).map(PathBuf::from).collect();
        if self.home.folders.is_empty() {
            let mesen = config::mesen_dir().and_then(|d| config::mesen_setting(&d, "GameFolder"));
            self.home.folders.extend(mesen.map(PathBuf::from).filter(|p| p.is_dir()));
        }
        self.read_folders();
    }
    pub(crate) fn add_folder(&mut self, dir: &Path) {
        if self.home.folders.iter().any(|d| d == dir) {
            self.say(t("Ce dossier est déjà dans la liste", "This folder is already in the list"));
        } else if self.home.folders.len() == MAX_FOLDERS {
            self.say(t("La liste des dossiers est pleine", "The folder list is full"));
        } else {
            self.home.folders.push(dir.to_path_buf());
            self.say(t("Dossier ajouté, je cherche les jeux", "Folder added, looking for games"));
        }
        self.read_folders();
    }
    /// Ne fait qu'oublier le dossier : rien n'y est effacé.
    pub(crate) fn remove_folder(&mut self, i: usize) {
        self.home.folders.remove(i);
        self.say(t("Dossier retiré de la liste, ses fichiers sont intacts", "Folder removed from the list, its files are untouched"));
        self.read_folders();
    }
    /// Garde la liste des dossiers dans les réglages et relit les jeux.
    pub(crate) fn read_folders(&mut self) {
        for i in 0..MAX_FOLDERS {
            match self.home.folders.get(i) {
                Some(d) => self.cfg.set(&folder_key(i), d.display()),
                None => self.cfg.remove(&folder_key(i)),
            }
        }
        self.home.download = None;
        self.home.status.clear();
        self.home.loading = Some(library::load(self.home.folders.clone(), self.cfg.saves(), self.covers_dir()));
    }
    fn covers_dir(&self) -> PathBuf {
        self.cfg.dir().join("Jaquettes")
    }
    /// Patch glissé sur la fenêtre : pour le jeu choisi sur l'accueil.
    pub(crate) fn add_patch(&mut self, file: &Path) {
        if self.screen != Screen::Home {
            return self.say(t("Reviens à l'accueil et choisis le jeu à traduire", "Go back home and pick the game first"));
        }
        let Some(g) = self.home.selected_mut() else { return };
        let path = g.path.clone();
        match library::install_patch(&path, file) {
            Ok(()) => {
                log(format!("Patch ajouté à {} : {}", path.display(), file.display()));
                g.saves = library::Saves::read(&path, &self.cfg.saves());
                self.start(&path, None);
            }
            Err(e) => {
                log(format!("Patch refusé : {e}"));
                self.say(e);
            }
        }
    }
    pub(crate) fn set_cover(&mut self, image: &Path) {
        let dir = self.covers_dir();
        let Some(g) = self.home.selected_mut() else { return };
        let dir = covers::folder(&dir, g.console);
        let ext = image.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let file = dir.join(format!("{}.{ext}", g.name));
        let ok = std::fs::read(image).ok().filter(|d| image::load_from_memory(d).is_ok());
        if ok.is_some_and(|d| config::write_safely(&file, &d).is_ok()) {
            self.images.forget(&file);
            g.cover = Some(file);
            self.say(t("Jaquette mise à jour", "Box art updated"));
        } else {
            self.say(t("Image inutilisable", "Could not use this image"));
        }
    }
    #[cfg(windows)]
    pub(crate) fn ask_folder(&mut self) {
        let mut d = rfd::FileDialog::new().set_title(t("Dossier de tes jeux", "Game folder"));
        if let Some(p) = self.cfg.get("dossier_jeux") {
            d = d.set_directory(p);
        }
        if let Some(p) = d.pick_folder() {
            self.add_folder(&p);
        }
    }
    #[cfg(windows)]
    fn ask_game(&mut self) {
        const GAMES: [&str; 23] = [
            "nes", "fds", "zip", "7z", "sms", "gg", "sg", "md", "gen", "bin", "smd", "32x", "cue", "chd", "sfc", "smc", "fig", "swc",
            "gb", "gbc", "gba", "agb", "pce",
        ];
        let mut d = rfd::FileDialog::new().add_filter(t("Jeux", "Games"), &GAMES);
        if let Some(p) = self.cfg.get("dossier_jeux") {
            d = d.set_directory(p);
        }
        if let Some(p) = d.pick_file() {
            self.start(&p, None);
        }
    }
    #[cfg(not(windows))]
    pub(crate) fn ask_folder(&mut self) {
        self.say(t("Glisse un dossier de jeux sur la fenêtre", "Drop a game folder on the window"));
    }
    #[cfg(not(windows))]
    fn ask_game(&mut self) {
        self.say(t("Glisse un jeu sur la fenêtre", "Drop a game on the window"));
    }

    /// Reçoit la liste des jeux et les jaquettes, et fait avancer les animations.
    pub(crate) fn home_tick(&mut self, dt: f64) {
        while let Some(f) = self.home.loading.as_ref().and_then(|r| r.try_recv().ok()) {
            match f {
                Found::List(list) => {
                    let covers = list.iter().filter(|g| g.cover.is_some()).count();
                    let last = self.cfg.get("dernier_jeu").map(PathBuf::from);
                    let of_last = list.iter().find(|g| Some(&g.path) == last.as_ref()).map(|g| Shelf::Of(g.console));
                    let shelf = self.cfg.get("dernier_rayon").and_then(Shelf::from_key).or(of_last);
                    let h = &mut self.home;
                    h.receive(list, shelf);
                    let each: Vec<_> = h.shelves.iter().map(|s| format!("{} {}", s.name(), h.count(*s))).collect();
                    log(format!("{} jeux trouvés, {covers} avec jaquette : {}", h.library.len(), each.join(", ")));
                    if let Some(i) = h.games.iter().position(|i| Some(&h.library[*i].path) == last.as_ref()) {
                        (h.game, h.scroll) = (i, i as f32);
                    }
                    if h.games.is_empty() && h.zone == Zone::Games {
                        (h.zone, h.under) = (Zone::Consoles, Zone::Consoles);
                    }
                }
                Found::Saves(path, saves) => {
                    if let Some(g) = self.home.library.iter_mut().find(|g| g.path == path) {
                        g.saves = Some(saves);
                    }
                }
                Found::End => {
                    self.home.loading = None;
                    if self.home.by_date {
                        self.home.fill();
                    }
                    self.start_downloads();
                }
            }
        }
        while let Some(p) = self.home.download.as_ref().and_then(|d| d.news.try_recv().ok()) {
            match p {
                Progress::Game(n, total, path, file) => {
                    self.home.status = format!("{} {n}/{total}", t("Jaquettes", "Box art"));
                    if let Some(g) = self.home.library.iter_mut().find(|g| g.path == path) {
                        g.cover = file.or(g.cover.take());
                    }
                }
                Progress::End => {
                    self.home.download = None;
                    self.home.status.clear();
                }
            }
        }

        let (w, _) = self.g.ui_view();
        let h = &mut self.home;
        let ms = (dt as f32 * 1000.0).min(100.0);
        towards(&mut h.panel, (h.zone == Zone::Saves) as u8 as f32, ms / 55.0);
        let n = h.games.len() as f32;
        let mut target = h.game as f32;
        if n > 0.0 && h.loops(w) {
            // Par le chemin le plus court.
            target = h.scroll + (target - h.scroll + n * 1.5).rem_euclid(n) - n / 2.0;
        }
        towards(&mut h.scroll, target, ms / 75.0);
        if h.scroll == target {
            h.scroll = h.game as f32;
        }
        towards(&mut h.shelf_scroll, h.shelf as f32, ms / 75.0);
        if h.replace.is_some_and(|r| r.1.elapsed() > Duration::from_millis(3500)) {
            h.replace = None;
        }
    }
    pub(crate) fn start_downloads(&mut self) {
        if !self.cfg.flag("jaquettes_auto", true) || self.home.download.is_some() {
            return;
        }
        let want: Vec<Wanted> = self
            .home
            .library
            .iter()
            .filter(|g| g.cover.is_none())
            .map(|g| Wanted {
                name: g.name.clone(),
                path: g.path.clone(),
                crc: g.saves.as_ref().map_or([0; 2], |s| s.crc),
                console: g.console,
                disk: g.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fds")),
            })
            .collect();
        if !want.is_empty() {
            self.home.download = Some(Downloader::start(self.covers_dir(), want, self.playing.clone()));
        }
    }

    // --- Commandes ---

    pub(crate) fn home_nav(&mut self, n: Nav) {
        let count = self.home.games.len();
        match self.home.zone {
            Zone::Menu => match n {
                Nav::Left => self.home.menu = (self.home.menu + MENU.len() - 1) % MENU.len(),
                Nav::Right => self.home.menu = (self.home.menu + 1) % MENU.len(),
                Nav::Down | Nav::Back => self.home.zone = self.home.under,
                Nav::Ok => self.enter(MENU[self.home.menu].0),
                _ => {}
            },
            Zone::Consoles => {
                let shelves = self.home.shelves.len();
                match n {
                    Nav::Left if shelves > 0 => self.choose_shelf((self.home.shelf + shelves - 1) % shelves),
                    Nav::Right if shelves > 0 => self.choose_shelf((self.home.shelf + 1) % shelves),
                    Nav::Up => self.home.zone = Zone::Menu,
                    Nav::Ok if self.home.library.is_empty() => self.ask_folder(),
                    Nav::Ok | Nav::Down if self.home.games.is_empty() => {
                        self.say(t("Choisis un jeu, puis ajoute-le aux favoris", "Pick a game, then add it to the favourites"));
                    }
                    Nav::Ok | Nav::Down => (self.home.zone, self.home.under) = (Zone::Games, Zone::Games),
                    _ => {}
                }
            }
            Zone::Games => match n {
                Nav::Back => (self.home.zone, self.home.under) = (Zone::Consoles, Zone::Consoles),
                Nav::Favourite => self.toggle_favourite(),
                Nav::Left if count > 0 => self.home.game = (self.home.game + count - 1) % count,
                Nav::Right if count > 0 => self.home.game = (self.home.game + 1) % count,
                Nav::Up => self.home.zone = Zone::Menu,
                Nav::Down if count > 0 => {
                    self.home.zone = Zone::Saves;
                    self.home.slot = 0;
                }
                Nav::Select if count > 0 => {
                    self.home.by_date = !self.home.by_date;
                    self.cfg.set_flag("tri_date", self.home.by_date);
                    self.home.fill();
                    self.say(if self.home.by_date { t("Tri par date", "Sorted by date") } else { t("Tri par titre", "Sorted by title") });
                }
                Nav::Ok => match self.home.selected().map(|g| g.path.clone()) {
                    Some(p) => self.start(&p, None),
                    None => self.ask_folder(),
                },
                _ => {}
            },
            Zone::Saves => {
                if n == Nav::Favourite {
                    return self.toggle_favourite();
                }
                if n != Nav::Select {
                    self.home.replace = None;
                }
                match n {
                    Nav::Left => self.home.slot = (self.home.slot + STATES - 1) % STATES,
                    Nav::Right => self.home.slot = (self.home.slot + 1) % STATES,
                    Nav::Up | Nav::Back => self.home.zone = Zone::Games,
                    Nav::Select => self.store_last(),
                    Nav::Ok => {
                        let slot = self.home.slot;
                        let used = |g: &Entry| g.saves.as_ref().is_some_and(|s| s.states[slot]);
                        if let Some(p) = self.home.selected().filter(|g| used(g)).map(|g| g.path.clone()) {
                            self.start(&p, Some(slot));
                        }
                    }
                    Nav::Down | Nav::Favourite => {}
                }
            }
        }
    }
    fn choose_shelf(&mut self, i: usize) {
        self.home.shelf = i;
        self.home.fill();
        self.cfg.set("dernier_rayon", self.home.shelf().key());
    }
    fn toggle_favourite(&mut self) {
        let h = &mut self.home;
        let Some(i) = h.games.get(h.game) else { return };
        let done = h.favourites.toggle(&h.library[*i]);
        if h.shelf() == Shelf::Favourites {
            h.fill();
            if h.games.is_empty() {
                (h.zone, h.under) = (Zone::Consoles, Zone::Consoles);
            }
        }
        match done {
            Ok(true) => self.say(t("Ajouté aux favoris", "Added to favourites")),
            Ok(false) => self.say(t("Retiré des favoris", "Removed from favourites")),
            Err(e) => {
                log(format!("Favoris non enregistrés : {e}"));
                self.say(t("Favoris non enregistrés", "Favourites not saved"));
            }
        }
    }
    /// Touche des favoris sur la manette du joueur.
    fn favourite_key(&self) -> &'static str {
        match self.input.pads.first() {
            Some(p) if p.model.shows(Key::West) => p.model.label(Key::West),
            Some(_) => "SELECT 1 s",
            None => "F2",
        }
    }
    fn enter(&mut self, e: Entrance) {
        match e {
            Entrance::Display => self.popup = Some(Popup::display(&self.cfg)),
            Entrance::Pads => self.popup = Some(Popup::pads()),
            Entrance::Options => self.popup = Some(Popup::Options(0)),
            Entrance::Language => {
                lang::set_english(!lang::english());
                self.cfg.set("langue", if lang::english() { "en" } else { "fr" });
            }
            Entrance::Folder => self.popup = Some(Popup::Folders(0)),
            Entrance::Open => self.ask_game(),
            Entrance::Speedrun => self.toggle_speedrun(),
            Entrance::Journal => self.popup = Some(Popup::Journal(None)),
            Entrance::Quit => self.quit = true,
        }
    }
    pub(crate) fn toggle_speedrun(&mut self) {
        let on = !self.cfg.flag("speedrun", false);
        self.cfg.set_flag("speedrun", on);
        if let Some(r) = &mut self.run {
            r.reset();
        }
    }
    /// Range la dernière partie dans l'emplacement choisi, ou le premier libre.
    fn store_last(&mut self) {
        let h = &mut self.home;
        let Some(s) = h.games.get(h.game).and_then(|i| h.library[*i].saves.as_mut()) else { return };
        if !s.states[0] {
            return self.say(t("Joue d'abord à ce jeu", "Play this game first"));
        }
        if h.slot == 0 {
            h.slot = (1..STATES).find(|i| !s.states[*i]).unwrap_or(1);
        }
        let slot = h.slot;
        if s.states[slot] && h.replace.map(|r| r.0) != Some(slot) {
            h.replace = Some((slot, Instant::now()));
            return self.say(t("Appuie encore pour remplacer", "Press again to replace this save"));
        }
        h.replace = None;
        let (done, picture) = (s.store(slot), s.picture(slot));
        self.images.forget(&picture);
        match done {
            Ok(()) => self.say(format!("{} {slot}", t("Partie rangée dans la case", "Saved in slot"))),
            Err(e) => {
                log(format!("Rangement impossible : {e}"));
                self.say(t("Sauvegarde impossible", "Could not save"));
            }
        }
    }
    pub(crate) fn home_wheel(&mut self, y: i32) {
        self.home.zone = self.home.under;
        self.home_nav(if y > 0 { Nav::Right } else { Nav::Left });
    }
    pub(crate) fn home_click(&mut self, a: Act) {
        match a {
            Act::Menu(i) => {
                (self.home.zone, self.home.menu) = (Zone::Menu, i);
                self.enter(MENU[i].0);
            }
            Act::Shelf(i) if i == self.home.shelf && self.home.zone == Zone::Consoles => self.home_nav(Nav::Ok),
            Act::Shelf(i) => {
                self.home.zone = Zone::Consoles;
                self.choose_shelf(i);
            }
            Act::Card(i) if self.home.zone != Zone::Saves && i == self.home.game => {
                self.home.zone = Zone::Games;
                self.home_nav(Nav::Ok);
            }
            Act::Card(i) | Act::Thumb(i) => (self.home.zone, self.home.game) = (Zone::Games, i),
            Act::Slot(i) if self.home.slot == i => self.home_nav(Nav::Ok),
            Act::Slot(i) => (self.home.slot, self.home.replace) = (i, None),
            Act::Folder => self.ask_folder(),
            _ => {}
        }
    }

    // --- Dessin ---

    pub(crate) fn draw_home(&mut self) {
        let (w, h) = self.g.ui_view();
        self.g.fill(R::new(0.0, 0.0, w, h), BACK);
        if self.home.library.is_empty() {
            self.draw_empty(w, h);
        } else if self.home.under == Zone::Consoles {
            self.draw_shelves(w, h);
        } else {
            self.draw_carousel(w, h);
            self.draw_strip(w, h);
            self.draw_saves(w, h);
        }
        self.draw_home_bottom(w, h);
        self.draw_top(w);
    }

    fn draw_top(&mut self, w: f32) {
        self.g.fill(R::new(0.0, 0.0, w, TOP - 14.0), BODY);
        self.g.fill(R::new(0.0, TOP - 14.0, w, 14.0), DARK);
        self.g.fill(R::new(0.0, TOP - 9.0, w, 4.0), RED);
        self.g.text(concat!("VERSION ", env!("CARGO_PKG_VERSION")), 28.0, 9.0, 10.0, BAND);
        self.g.text("CONSOLES", 28.0, 27.0, 13.0, DARK);
        self.g.text("POYPOY", 28.0, 48.0, 24.0, RED);
        const STEP: f32 = 68.0;
        let left = w - 24.0 - MENU.len() as f32 * STEP;
        for (i, (entry, icon)) in MENU.iter().enumerate() {
            let area = R::new(left + i as f32 * STEP, 6.0, STEP, 56.0);
            let on = i == self.home.menu && self.home.zone == Zone::Menu;
            if on {
                self.g.round(R::new(area.x + 8.0, area.y + 2.0, area.w - 16.0, area.h - 4.0), 6.0, RED);
            }
            self.g.pixels(*icon, area.center(36.0, 36.0), |_| if on { WHITE } else { DARK });
            if on {
                let label = match entry {
                    Entrance::Display => t("AFFICHAGE", "DISPLAY").to_string(),
                    Entrance::Pads => t("MANETTES", "GAMEPADS").into(),
                    Entrance::Options => "OPTIONS".into(),
                    Entrance::Language => t("LANGUE : FRANÇAIS", "LANGUAGE: ENGLISH").into(),
                    Entrance::Folder => t("DOSSIERS DE JEUX", "GAME FOLDERS").into(),
                    Entrance::Open => t("OUVRIR UN JEU", "OPEN A GAME").into(),
                    Entrance::Speedrun => format!("SPEEDRUN : {}", yes_no(self.cfg.flag("speedrun", false))),
                    Entrance::Journal => t("JOURNAL", "LOG").into(),
                    Entrance::Quit => t("QUITTER", "QUIT").into(),
                };
                let lw = gfx::width(&label, 12.0);
                self.g.text(&label, (area.cx() - lw / 2.0).min(w - 24.0 - lw), 68.0, 12.0, DARK);
            }
            self.clicks.push((area, Act::Menu(i)));
        }
    }

    /// Consoles qui ont des jeux, puis les favoris.
    fn draw_shelves(&mut self, w: f32, h: f32) {
        let cy = 290.0 + (h - 720.0) * 0.42;
        self.g.fill(R::new(0.0, cy - 100.0, w, 200.0), BAND);
        let mut order: Vec<usize> = (0..self.home.shelves.len()).collect();
        // Les plus éloignées d'abord.
        let far = |i: &usize| (*i as f32 - self.home.shelf_scroll).abs();
        order.sort_by(|a, b| far(b).total_cmp(&far(a)));
        for i in order {
            let shelf = self.home.shelves[i];
            let card = card_at(i as f32 - self.home.shelf_scroll, w, cy);
            if card.right() < 0.0 || card.x > w {
                continue;
            }
            self.g.round(card.shift(6.0, 8.0), 6.0, SHADOW);
            if i == self.home.shelf {
                self.g.round(card.inflate(7.0), 10.0, if self.home.zone == Zone::Menu { DARK } else { RED });
            }
            self.g.round(card, 5.0, WHITE);
            let art = R::new(card.x + 10.0, card.y + 10.0, card.w - 20.0, card.h - 72.0);
            self.g.fill(art, BODY_SHADE);
            shelves::draw(&mut self.g, shelf, art.inflate(-6.0));
            self.g.center(&cut(shelf.name(), ((card.w - 10.0) / 11.0) as usize), card.cx(), art.bottom() + 16.0, 11.0, DARK);
            let n = self.home.count(shelf);
            let count = format!("{n} {}", if n > 1 { t("jeux", "games") } else { t("jeu", "game") });
            self.g.center(&count, card.cx(), art.bottom() + 38.0, 10.0, BAND);
            self.clicks.push((card, Act::Shelf(i)));
        }
        self.g.center(self.home.shelf().name(), w / 2.0, cy + 184.0, 20.0, DARK);
        let status = self.home.status.clone();
        self.g.right(&status, w - 28.0, h - BOTTOM - 18.0, 10.0, DARK);
    }

    fn draw_carousel(&mut self, w: f32, h: f32) {
        let cy = 290.0 + (h - 720.0) * 0.42 - self.home.panel * 6.0;
        self.g.fill(R::new(0.0, cy - 100.0, w, 200.0), BAND);
        // Les plus éloignées d'abord.
        let middle = self.home.scroll.round() as i32;
        let range = (w / SPACING / 2.0).ceil() as i32 + 1;
        for d in (0..=range).rev() {
            self.draw_card(middle - d, w, cy);
            if d > 0 {
                self.draw_card(middle + d, w, cy);
            }
        }
        if self.home.panel < 0.5 {
            let title = self.home.selected().map(|g| cut(&g.title, ((w - 60.0) / 20.0) as usize)).unwrap_or_default();
            self.g.center(&title, w / 2.0, cy + 184.0, 20.0, DARK);
        }
    }
    fn draw_card(&mut self, position: i32, w: f32, cy: f32) {
        let n = self.home.games.len() as i32;
        let index = if self.home.loops(w) { position.rem_euclid(n) } else { position };
        if index < 0 || index >= n {
            return;
        }
        let index = index as usize;
        let game = self.home.at(index).clone();
        let card = card_at(position as f32 - self.home.scroll, w, cy);
        let (cw, ch, x) = (card.w, card.h, card.cx());
        self.g.round(card.shift(6.0, 8.0), 6.0, SHADOW);
        if index == self.home.game {
            self.g.round(card.inflate(7.0), 10.0, if self.home.zone == Zone::Menu { DARK } else { RED });
        }
        self.g.round(card, 5.0, WHITE);
        let art = R::new(card.x + 10.0, card.y + 10.0, cw - 20.0, ch - 72.0);
        self.draw_art(&game, art);
        let lines = wrap(&game.title, ((cw - 12.0) / 11.0) as usize, 2);
        let y = art.bottom() + if lines.len() == 1 { 16.0 } else { 9.0 };
        for (i, l) in lines.iter().enumerate() {
            self.g.center(l, x, y + i as f32 * 15.0, 11.0, DARK);
        }
        if game.saves.as_ref().is_some_and(|s| s.patched) {
            let tag = R::new(art.right() - 58.0, art.y + 4.0, 54.0, 18.0);
            self.g.round(tag, 4.0, RED);
            self.g.center("PATCH", tag.cx(), tag.cy() - 4.0, 9.0, WHITE);
        }
        if self.home.favourites.has(&game) {
            shelves::star(&mut self.g, R::new(art.x + 4.0, art.y + 4.0, 26.0, 26.0));
        }
        if self.home.shelf() == Shelf::Favourites {
            let wide = gfx::width(game.console.tag(), 9.0) + 14.0;
            let tag = R::new(art.x + 4.0, art.bottom() - 22.0, wide, 18.0);
            self.g.round(tag, 4.0, DARK);
            self.g.center(game.console.tag(), tag.cx(), tag.cy() - 4.0, 9.0, WHITE);
        }
        for i in 1..STATES {
            let used = game.saves.as_ref().is_some_and(|s| s.states[i]);
            let dot = R::new(x - 34.0 + (i - 1) as f32 * 18.0, card.bottom() - 18.0, 14.0, 10.0);
            self.g.fill(dot, if used { RED } else { DOT });
        }
        self.clicks.push((card, Act::Card(index)));
    }
    /// Jaquette, sinon image de la dernière partie, sinon cartouche dessinée.
    fn draw_art(&mut self, game: &Entry, area: R) {
        let last = || game.saves.as_ref().filter(|s| s.states[0]).map(|s| s.picture(0));
        let pic = game.cover.clone().or_else(last).and_then(|p| self.images.get(&p).map(|i| i as *const gfx::Picture));
        // SAFETY : l'image reste dans le cache, qui n'est pas modifié avant la fin de cette fonction.
        if let Some(p) = pic.map(|p| unsafe { &*p }) {
            self.g.fill(area, SLOT);
            let tex = if area.w < 80.0 { p.small.as_ref().unwrap_or(&p.tex) } else { &p.tex };
            self.g.image(tex, gfx::fit(area, p.w, p.h));
        } else {
            cartridge(&mut self.g, game, area);
        }
    }
    fn draw_strip(&mut self, w: f32, h: f32) {
        const STEP: f32 = 50.0;
        let n = self.home.games.len();
        let y = h - BOTTOM - 76.0;
        let shown = n.min(((w - 80.0) / STEP) as usize);
        let first = self.home.game.saturating_sub(shown / 2).min(n - shown);
        let left = (w - shown as f32 * STEP) / 2.0;
        for i in 0..shown {
            let index = first + i;
            let mut item = R::new(left + i as f32 * STEP + 3.0, y, 44.0, 50.0);
            if index == self.home.game {
                item.y -= 6.0;
                self.g.fill(item.inflate(4.0), RED);
            }
            self.g.fill(item, WHITE);
            let game = self.home.at(index).clone();
            self.draw_art(&game, item.inflate(-2.0));
            if self.home.panel == 0.0 {
                self.clicks.push((item, Act::Thumb(index)));
            }
        }
        let place = format!("{}  {}/{n}", self.home.shelf().name(), self.home.game + 1);
        self.g.text(&place, 28.0, y + 58.0, 10.0, DARK);
        let status = self.home.status.clone();
        self.g.right(&status, w - 28.0, y + 58.0, 10.0, DARK);
    }
    fn draw_saves(&mut self, w: f32, h: f32) {
        if self.home.panel == 0.0 {
            return;
        }
        let Some(game) = self.home.selected().cloned() else { return };
        let top = h - BOTTOM - PANEL_H * self.home.panel;
        let area = R::new(0.0, top, w, PANEL_H);
        self.g.fill(area, PANEL);
        self.g.fill(R { h: 4.0, ..area }, RED);
        self.g.center(t("POINTS DE SAUVEGARDE", "SUSPEND POINTS"), w / 2.0, top + 18.0, 14.0, WHITE);
        self.clicks.push((area, Act::None));
        const GAP: f32 = 14.0;
        let n = STATES as f32;
        let sw = ((w - 48.0 - GAP * (n - 1.0)) / n).min(160.0);
        let left = (w - n * sw - (n - 1.0) * GAP) / 2.0;
        for i in 0..STATES {
            let r = R::new(left + i as f32 * (sw + GAP), top + 46.0, sw, sw * 0.8);
            let on = i == self.home.slot;
            if on {
                self.g.round(r.inflate(5.0), 4.0, RED);
            }
            self.g.fill(r, SLOT);
            match game.saves.as_ref().filter(|s| s.states[i]) {
                Some(s) => {
                    if let Some(p) = self.images.get(&s.picture(i)) {
                        self.g.image(&p.tex, gfx::fit(r, 4.0, 3.0));
                    }
                }
                None => self.g.center(t("VIDE", "EMPTY"), r.cx(), r.cy() - 6.0, 12.0, GRAY),
            }
            let label = if i == 0 { t("Dernière", "Last game").to_string() } else { i.to_string() };
            self.g.center(&label, r.cx(), r.bottom() + 12.0, 11.0, if on { WHITE } else { GRAY });
            self.clicks.push((r, Act::Slot(i)));
        }
    }

    fn draw_home_bottom(&mut self, w: f32, h: f32) {
        let star = self.favourite_key();
        let hints: Vec<(&str, &str, Nav)> = match self.home.zone {
            Zone::Menu => vec![("A", t("Choisir", "Select"), Nav::Ok), ("B", t("Retour", "Back"), Nav::Back)],
            Zone::Saves => vec![
                ("A", t("Reprendre", "Resume"), Nav::Ok),
                ("SELECT", t("Ranger la partie", "Store last game"), Nav::Select),
                ("B", t("Retour", "Back"), Nav::Back),
            ],
            Zone::Consoles => vec![("A", t("Choisir", "Choose"), Nav::Ok), ("↑", t("Menu, quitter", "Menu, quit"), Nav::Up)],
            Zone::Games => vec![
                ("A", t("Jouer", "Play"), Nav::Ok),
                ("↓", t("Sauvegardes", "Saves"), Nav::Down),
                (star, t("Favori", "Favourite"), Nav::Favourite),
                ("SELECT", if self.home.by_date { t("Tri par titre", "Sort by title") } else { t("Tri par date", "Sort by date") }, Nav::Select),
                ("B", "Consoles", Nav::Back),
                ("↑", "Menu", Nav::Up),
            ],
        };
        self.draw_hints(w, h, &hints);
    }
    /// Barre du bas : chaque bouton avec son rôle, cliquable.
    pub(crate) fn draw_hints(&mut self, w: f32, h: f32, hints: &[(&str, &str, Nav)]) {
        const SIZE: f32 = 11.0;
        const GAP: f32 = 26.0;
        let top = h - BOTTOM;
        self.g.fill(R::new(0.0, top, w, BOTTOM), DARK);
        let button = |b: &str| if b.chars().count() == 1 { 26.0 } else { gfx::width(b, SIZE) + 20.0 };
        let total: f32 = hints.iter().map(|(b, l, _)| button(b) + 8.0 + gfx::width(l, SIZE) + GAP).sum::<f32>() - GAP;
        let mut x = (w - total) / 2.0;
        for (b, l, n) in hints {
            let r = R::new(x, top + 16.0, button(b), 26.0);
            self.g.round(r, 13.0, if *b == "A" || *b == "B" { RED } else { PANEL });
            self.g.center(b, r.cx(), top + 24.0, SIZE, WHITE);
            self.g.text(l, r.right() + 8.0, top + 24.0, SIZE, WHITE);
            let wide = r.w + 8.0 + gfx::width(l, SIZE);
            self.clicks.push((R::new(x - 6.0, top, wide + 12.0, BOTTOM), Act::Nav(*n)));
            x += wide + GAP;
        }
    }
    fn draw_empty(&mut self, w: f32, h: f32) {
        let cy = h / 2.0;
        let band = R::new(0.0, cy - 100.0, w, 200.0);
        self.g.fill(band, BAND);
        if self.home.loading.is_some() {
            return self.g.center(t("CHARGEMENT...", "LOADING..."), w / 2.0, cy - 8.0, 16.0, WHITE);
        }
        self.g.center(t("AUCUN JEU", "NO GAMES YET"), w / 2.0, cy - 60.0, 22.0, WHITE);
        let text = t("Choisis le dossier qui contient tes jeux", "Choose the folder that contains your games");
        for (i, l) in wrap(text, ((w - 60.0) / 13.0) as usize, 3).iter().enumerate() {
            self.g.center(l, w / 2.0, cy - 10.0 + i as f32 * 22.0, 13.0, WHITE);
        }
        self.clicks.push((band, Act::Folder));
    }
}

const MAX_FOLDERS: usize = 9;
/// « dossier_jeux », puis « dossier_jeux.2 »… : le premier est celui des anciennes versions.
fn folder_key(i: usize) -> String {
    if i == 0 { "dossier_jeux".into() } else { format!("dossier_jeux.{}", i + 1) }
}
/// Place d'une carte du carrousel, `offset` cartes à droite du milieu.
fn card_at(offset: f32, w: f32, cy: f32) -> R {
    let focus = (1.0 - offset.abs()).max(0.0);
    let (cw, ch) = (188.0 + 50.0 * focus, 246.0 + 70.0 * focus);
    let x = w / 2.0 + offset * SPACING + offset.clamp(-1.0, 1.0) * 16.0;
    R::new(x - cw / 2.0, cy - ch / 2.0, cw, ch)
}

/// Cartouche générique, pour un jeu sans jaquette et jamais lancé.
fn cartridge(g: &mut Gfx, game: &Entry, area: R) {
    g.fill(area, BODY_SHADE);
    let u = (area.w / 24.0).min(area.h / 26.0);
    let body = area.center(u * 20.0, u * 22.0);
    g.fill(body, BAND);
    for i in 0..4 {
        g.fill(R::new(body.x + u, body.y + u * (1.0 + i as f32 * 1.5), u * 4.0, u * 0.8), BACK);
    }
    let hash = game.name.chars().fold(0u32, |h, c| (h.wrapping_mul(31).wrapping_add(c as u32)) & 0xFF_FFFF);
    let label = R::new(body.x + u * 6.0, body.y, u * 13.0, u * 17.0);
    g.fill(label, LABELS[hash as usize % LABELS.len()]);
    g.fill(R::new(label.x, label.bottom() - u * 2.0, label.w, u), WHITE);
    if area.w > 100.0 {
        let size = (u * 1.3).floor();
        for (i, l) in wrap(&game.title.to_uppercase(), (label.w / size) as usize, 5).iter().enumerate() {
            g.center(l, label.cx(), label.y + u + i as f32 * size * 1.5, size, WHITE);
        }
    }
}
