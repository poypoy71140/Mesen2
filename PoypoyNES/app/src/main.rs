//! Consoles Poypoy : la fenêtre, la boucle de jeu et les commandes.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod covers;
#[cfg(feature = "essai")]
mod fake_pads;
mod game;
mod gfx;
mod home;
mod shelves;
mod icons;
mod input;
mod journal;
mod lang;
mod library;
mod menus;
mod pacer;
mod pads;
mod panels;
mod roles;
mod speedrun;
mod tv;
mod twins;
mod video;
mod zelda_map;

use config::Config;
use game::Console;
use gfx::{Gfx, R};
use home::Home;
use input::{Input, FAST, FAVOURITE, LOAD, MENU, PLAYERS, REPORT, SAVE};
use journal::log;
use lang::t;
use library::Session;
use menus::Popup;
use nes_core::nes::*;
use nes_core::rom::Expansion;
use nes_core::{palette, Region};
use pacer::Pacer;
use panels::Panel;
use sdl2::audio::{AudioQueue, AudioSpecDesired};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::{Keycode, Mod};
use sdl2::mouse::MouseButton;
use sdl2::video::{FullscreenType, Window};
use speedrun::Speedrun;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use video::{Format, Video};

const RATE: i32 = 48_000;
/// Bits des commandes de l'application, que le jeu ne reçoit pas.
const COMMANDS: u32 = 0xFF00;
/// Son gardé d'avance : assez pour ne jamais craquer, assez peu pour rester réactif.
const AUDIO_AHEAD: f64 = 2_400.0;
/// Une valeur sur quatre octets pour chaque oreille.
const FRAME_BYTES: f64 = 8.0;
/// Son et boutons gardés pour un défaut signalé.
const MEMORY_SECONDS: usize = 10;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Playing,
    Paused,
}

/// Une impulsion de navigation, venue du clavier ou d'une manette.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Nav {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Select,
    Favourite,
}

/// Ce que fait un clic sur une zone de l'écran.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    None,
    Nav(Nav),
    Menu(usize),
    Card(usize),
    Shelf(usize),
    Thumb(usize),
    Slot(usize),
    Folder,
    Row(usize),
    Close,
    Skip,
    PadPlayer(usize),
    PadModel(usize),
    PadSetup(usize),
    PadScheme(usize),
    Multitap,
    CopyLog,
    CopyPrevious,
    OpenLogs,
}

/// Mesures de la dernière minute, pour le journal.
struct Perf {
    since: Instant,
    frames: u32,
    /// Temps de calcul d'une image du jeu : total et maximum, en secondes.
    emu: (f64, f64),
    hitches: u32,
    worst: f64,
    dry: u32,
    lag: u64,
    late: u32,
    quiet_until: Instant,
}
impl Perf {
    fn new() -> Self {
        let now = Instant::now();
        // Les premières images après une reprise sont toujours irrégulières.
        let quiet_until = now + Duration::from_secs(1);
        Perf { since: now, frames: 0, emu: (0.0, 0.0), hitches: 0, worst: 0.0, dry: 0, lag: 0, late: 0, quiet_until }
    }
}

struct App {
    cfg: Config,
    g: Gfx,
    video: Video,
    clipboard: sdl2::clipboard::ClipboardUtil,
    input: Input,
    images: covers::Cache,
    pads: pads::Images,
    palette: [u32; 512],
    audio: Option<AudioQueue<f32>>,
    audio_level: f64,
    pacer: Pacer,
    screen: Screen,
    popup: Option<Popup>,
    /// Horloge des clignotements.
    blink: Instant,
    home: Home,
    pause_sel: usize,
    clicks: Vec<(R, Act)>,

    session: Option<Session>,
    /// Cadence du jeu que l'écran doit suivre (60 ou 50) ; et l'a-t-on changé pour ça ?
    tv_wanted: Option<u32>,
    tv_changed: bool,
    /// Accessoire prévu pour ce jeu, avant le choix du joueur.
    game_expansion: Expansion,
    panel: Option<Box<dyn Panel>>,
    panel_on: bool,
    panel_at: Instant,
    run: Option<Speedrun>,

    toast: Option<(String, Instant)>,
    held: u32,
    repeat_at: Instant,
    /// Select n'agit qu'au relâchement : avec Start, il ouvre le menu.
    select_armed: bool,
    select_since: Instant,
    /// Boutons restés enfoncés depuis un menu : ignorés par le jeu jusqu'au relâchement.
    mute: u32,
    buttons: [u32; PLAYERS],
    /// Ceux que le jeu a reçus à la dernière image.
    pressed: [u32; PLAYERS],
    flush_at: Instant,
    volume: u32,
    stats: bool,
    fast: bool,
    /// Avance rapide demandée par une manette.
    fast_pad: bool,
    fps_count: (u32, Instant, f64),
    playing: Arc<AtomicBool>,
    quit: bool,

    perf: Perf,
    /// Durée du dernier dessin et de la dernière attente de l'écran.
    last_draw: (f64, f64),
    sound_memory: VecDeque<f32>,
    /// (image du jeu, joueur, boutons)
    input_memory: VecDeque<(u64, usize, u32)>,
    frame_no: u64,
    jam_said: bool,
}

fn main() {
    if let Err(e) = run() {
        log(format!("Démarrage impossible : {e}"));
        let _ = sdl2::messagebox::show_simple_message_box(
            sdl2::messagebox::MessageBoxFlag::ERROR,
            "Consoles Poypoy",
            &format!("Consoles Poypoy n'a pas pu démarrer : {e}"),
            None,
        );
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cfg = Config::open();
    journal::open(cfg.dir());
    lang::set_english(cfg.get("langue") == Some("en"));
    let _ = std::fs::create_dir_all(cfg.dir().join("BIOS"));
    if let Some(i) = &cfg.imported {
        log(i);
    }
    for (k, v) in [
        ("SDL_WINDOWS_DPI_AWARENESS", "permonitorv2"),
        // Une seule image en attente, contre trois avec Direct3D 9 : autant de retard en moins
        // aux commandes. Sans Direct3D 11, SDL choisit lui-même.
        ("SDL_RENDER_DRIVER", cfg.get("rendu").unwrap_or(if cfg!(windows) { "direct3d11" } else { "" })),
        ("SDL_RENDER_BATCHING", "1"),
        // Manettes Switch, y compris les NES sans fil, lues directement.
        ("SDL_JOYSTICK_HIDAPI", "1"),
        ("SDL_JOYSTICK_HIDAPI_SWITCH", "1"),
        ("SDL_JOYSTICK_HIDAPI_JOY_CONS", "1"),
        ("SDL_JOYSTICK_HIDAPI_COMBINE_JOY_CONS", "0"),
        ("SDL_JOYSTICK_HIDAPI_NINTENDO_CLASSIC", "1"),
        ("SDL_JOYSTICK_THREAD", "1"),
    ] {
        sdl2::hint::set(k, v);
    }
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let window = video
        .window("Consoles Poypoy", 1280, 720)
        .position_centered()
        .resizable()
        .allow_highdpi()
        .build()
        .map_err(|e| e.to_string())?;
    let refresh = refresh_rate(&window);
    let mut cv = window.into_canvas().present_vsync().build().map_err(|e| e.to_string())?;
    let _ = cv.window_mut().set_minimum_size(480, 360);
    if cfg.flag("plein_ecran", false) {
        let _ = cv.window_mut().set_fullscreen(FullscreenType::Desktop);
    }
    let audio = sdl.audio().ok().and_then(|a| {
        let want = AudioSpecDesired { freq: Some(RATE), channels: Some(2), samples: Some(512) };
        match a.open_queue::<f32, _>(None, &want) {
            Ok(q) => {
                let s = q.spec();
                log(format!("Son : {}, {} Hz, tampon de {} échantillons", a.current_audio_driver(), s.freq, s.samples));
                Some(q)
            }
            Err(e) => {
                log(format!("Aucun son : {e}"));
                None
            }
        }
    });
    log(format!(
        "PC : {}, {} processeurs, {} Go de mémoire",
        std::env::consts::OS,
        sdl2::cpuinfo::cpu_count(),
        (sdl2::cpuinfo::system_ram() + 512) / 1024
    ));
    log_display(&cv);

    let now = Instant::now();
    let volume = cfg.get("volume").and_then(|v| v.parse().ok()).unwrap_or(80).min(100);
    let g = Gfx::new(cv)?;
    let mut app = App {
        video: Video::new(&g, Format::NES)?,
        g,
        clipboard: video.clipboard(),
        input: Input::new(sdl.joystick()?, sdl.game_controller()?),
        images: covers::Cache::new(),
        pads: pads::Images::default(),
        palette: palette::table(),
        audio,
        audio_level: AUDIO_AHEAD,
        pacer: Pacer::new(60.0988, refresh),
        screen: Screen::Home,
        popup: None,
        blink: now,
        home: Home::new(),
        pause_sel: 0,
        clicks: Vec::new(),
        session: None,
        tv_wanted: None,
        tv_changed: false,
        game_expansion: Expansion::Standard,
        panel: None,
        panel_on: false,
        panel_at: now,
        run: None,
        toast: None,
        held: 0,
        repeat_at: now,
        select_armed: false,
        select_since: now,
        mute: 0,
        buttons: [0; PLAYERS],
        pressed: [0; PLAYERS],
        flush_at: now,
        volume,
        stats: cfg.flag("mesures", false),
        fast: false,
        fast_pad: false,
        fps_count: (0, now, 0.0),
        playing: Arc::new(AtomicBool::new(false)),
        quit: false,
        perf: Perf::new(),
        last_draw: (0.0, 0.0),
        sound_memory: VecDeque::new(),
        input_memory: VecDeque::new(),
        frame_no: 0,
        jam_said: false,
        cfg,
    };
    app.home.favourites = shelves::Favourites::open(app.cfg.dir());
    if let Some(i) = app.cfg.imported.clone() {
        app.say(i);
    }
    app.find_folder();
    if let Some(p) = std::env::args_os().nth(1) {
        app.start(Path::new(&p), None);
    }

    let mut pump = sdl.event_pump()?;
    let mut last = Instant::now();
    #[cfg(feature = "essai")]
    let mut fake = fake_pads::Fake::new(app.cfg.dir().join("faux.txt"));
    while !app.quit {
        #[cfg(feature = "essai")]
        fake.tick();
        for e in pump.poll_iter() {
            app.event(e);
        }
        // Pas pendant un réglage : la manette en cours changerait de place dans la liste.
        if !matches!(app.popup, Some(Popup::Setup { .. })) && app.input.settle() {
            app.toast = None;
            if let Some(p) = app.input.pads.last().filter(|_| app.popup.is_none()) {
                app.say(format!("{} {} : {}", t("Joueur", "Player"), p.player + 1, p.name()));
            }
        }
        let four = app.session.as_ref().is_some_and(|s| s.game.nes().is_some_and(|n| is_four(n.expansion)));
        let console = app.session.as_ref().map(|s| s.console).or(app.home.console());
        app.input.set_layout(console.unwrap_or(Console::Nes).layout());
        // En dehors du jeu, chaque manette compte, quel que soit son numéro.
        let (buttons, menu) = app.input.read(&pump.keyboard_state(), four);
        app.buttons = buttons;
        if app.tune_screen() {
            // L'attente du nouvel affichage n'est pas un retard du PC.
            last = Instant::now();
        }
        app.navigate(if app.menus_open() { menu } else { buttons.iter().fold(0, |a, b| a | b) });

        let now = Instant::now();
        let dt = (now - last).as_secs_f64();
        last = now;
        if app.screen == Screen::Playing {
            app.watch(dt);
            let mouse = pump.mouse_state();
            app.play(dt, (mouse.x(), mouse.y(), mouse.left()));
        }
        let begin = Instant::now();
        app.draw(dt);
        let drawn = Instant::now();
        app.g.cv.present();
        app.last_draw = ((drawn - begin).as_secs_f64(), drawn.elapsed().as_secs_f64());
        // Sans synchronisation verticale (ou fenêtre cachée), ne pas occuper le PC pour rien.
        if now.elapsed() < Duration::from_millis(2) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    app.leave_game();
    app.tune_screen();
    journal::close();
    Ok(())
}

/// Fréquence de l'écran où se trouve la fenêtre.
fn refresh_rate(w: &Window) -> f64 {
    let mode = w.display_index().and_then(|i| w.subsystem().current_display_mode(i));
    mode.map_or(60, |m| m.refresh_rate) as f64
}
fn log_display(cv: &sdl2::render::Canvas<Window>) {
    let w = cv.window();
    let mode = w.display_index().and_then(|i| w.subsystem().current_display_mode(i));
    let screen = mode.map_or("inconnu".into(), |m| format!("{} x {} à {} Hz", m.w, m.h, m.refresh_rate));
    let info = cv.info();
    let vsync = info.flags & sdl2::sys::SDL_RendererFlags::SDL_RENDERER_PRESENTVSYNC as u32 != 0;
    let (ow, oh) = cv.output_size().unwrap_or_default();
    log(format!(
        "Affichage : {}, écran {screen}, fenêtre {ow} x {oh}, synchronisation verticale {}",
        info.name,
        if vsync { "active" } else { "ABSENTE" }
    ));
}
fn is_four(e: Expansion) -> bool {
    matches!(e, Expansion::FourScore | Expansion::FamicomFour)
}
fn hz(r: Region) -> &'static str {
    if r == Region::Ntsc { "60 Hz" } else { "50 Hz" }
}

impl App {
    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    // --- Partie ---

    /// Lance un jeu, au début ou depuis un emplacement.
    fn start(&mut self, path: &Path, slot: Option<usize>) {
        self.leave_game();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let s = match Session::load(&self.cfg, path, RATE as f64) {
            Ok(s) => s,
            Err(e) => {
                log(format!("Ce jeu ne démarre pas : {name} ({e})"));
                self.screen = Screen::Home;
                return self.say(format!("{} : {e}", t("Ce jeu ne démarre pas", "This game does not start")));
            }
        };
        let board = s.game.nes().map(|n| {
            let b = &n.cart.board;
            format!(
                "circuit {}.{}, programme {} Ko, dessins {} Ko, RAM {} Ko{}, ",
                s.mapper,
                b.submapper,
                b.prg_len() / 1024,
                b.chr_rom_len() / 1024,
                b.wram_len() / 1024,
                if b.battery { " avec pile" } else { "" }
            )
        });
        log(format!(
            "Jeu : {name}, {}, empreinte {:08X}, {}{} d'après : {}{}",
            s.console.name(),
            s.id,
            board.unwrap_or_default(),
            hz(s.auto_region),
            s.region_source,
            if s.game.region() == s.auto_region { "" } else { " (vitesse changée par le joueur)" }
        ));
        self.cfg.set("dernier_jeu", path.display());
        if let Some(p) = &s.patch {
            log(format!("Patch appliqué : {p}, la vitesse reste celle du jeu d'origine"));
        }
        let applied = s.patch.as_ref().map(|p| format!("{} {p}", t("Patch appliqué :", "Patch applied:")));
        for n in [&s.notice, &s.warning].into_iter().flatten() {
            log(n);
        }
        if let Some(n) = s.warning.clone().or(s.notice.clone()).or(applied) {
            self.toast = Some((n, Instant::now()));
        }
        self.run = s.game.nes().and_then(|n| Speedrun::new(n, &s.title, s.id, self.cfg.dir()));
        self.panel = s.game.nes().and_then(|_| panels::find(&s.title, s.id));
        self.panel_on = false;
        self.game_expansion = s.game.nes().map_or(Expansion::Standard, |n| n.expansion);
        self.session = Some(s);
        self.apply_multitap();
        self.frame_no = 0;
        self.jam_said = false;
        self.sound_memory.clear();
        self.input_memory.clear();
        self.pause_sel = 0;
        self.popup = None;
        self.home.show_games(path);
        if let Some(n) = slot {
            self.load_slot(n);
        }
        self.resume();
    }
    /// Quitte le jeu ; la partie est gardée pour pouvoir être reprise.
    fn leave_game(&mut self) {
        self.playing.store(false, Ordering::Relaxed);
        self.flush();
        if self.session.is_some() {
            if self.screen == Screen::Playing {
                self.report_perf();
            }
            if self.frame_no > 0 {
                self.save_slot(0);
            }
        }
        if let Some(mut p) = self.panel.take() {
            p.free();
        }
        self.run = None;
        if let Some(s) = self.session.take() {
            log(format!("Fin de la partie : {}", s.title));
            self.home.refresh_saves();
        }
        if let Some(a) = &self.audio {
            a.pause();
            a.clear();
        }
    }
    fn flush(&mut self) {
        self.flush_at = Instant::now();
        if let Some(Err(e)) = self.session.as_mut().map(Session::flush) {
            log(&e);
            self.say(e);
        }
    }
    fn resume(&mut self) {
        self.screen = Screen::Playing;
        self.playing.store(true, Ordering::Relaxed);
        // Tout ce qui est encore tenu, jusqu'au relâchement.
        self.mute = u32::MAX;
        self.fps_count = (0, Instant::now(), 0.0);
        self.pacer.set_fps(self.session.as_ref().map_or(60.0, |s| s.game.fps()));
        if let Some(a) = &self.audio {
            a.clear();
            let _ = a.queue_audio(&vec![0.0; 2 * AUDIO_AHEAD as usize]);
            a.resume();
        }
        self.audio_level = AUDIO_AHEAD;
        self.perf = Perf::new();
        self.perf.lag = self.session.as_ref().and_then(|s| s.game.lag()).unwrap_or(0);
        self.perf.late = self.pacer.late;
    }
    fn pause(&mut self) {
        self.screen = Screen::Paused;
        (self.fast, self.fast_pad) = (false, false);
        // Les boutons n'ont pas le même rôle dans les menus : ceux qui sont tenus ne comptent pas.
        self.held = u32::MAX;
        self.repeat_at = Instant::now() + Duration::from_millis(400);
        self.playing.store(false, Ordering::Relaxed);
        self.report_perf();
        self.flush();
        if let Some(a) = &self.audio {
            a.pause();
        }
    }
    fn go_home(&mut self) {
        self.leave_game();
        self.popup = None;
        self.screen = Screen::Home;
    }

    /// Image du jeu en RGBA, et sa taille.
    fn frame_rgba(&self) -> (Vec<u8>, (u32, u32)) {
        let Some(s) = &self.session else { return (Vec::new(), (0, 0)) };
        let (px, f) = (s.game.pixels(&self.palette), s.game.format());
        (px.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255]).collect(), (f.w as u32, f.h as u32))
    }
    fn save_slot(&mut self, slot: usize) {
        let (image, size) = self.frame_rgba();
        let Some(s) = &mut self.session else { return };
        match s.save_slot(slot, &image, size) {
            Ok(p) => {
                self.images.forget(&p);
                if slot > 0 {
                    log(format!("Partie enregistrée, emplacement {slot}"));
                    self.say(format!("{} {slot}", t("Partie rangée dans la case", "Saved in slot")));
                }
            }
            Err(e) => {
                log(&e);
                self.say(e);
            }
        }
    }
    fn load_slot(&mut self, slot: usize) -> bool {
        let Some(s) = &mut self.session else { return false };
        let r = s.load_slot(slot);
        self.pacer.set_fps(s.game.fps());
        if let Some(r) = &mut self.run {
            r.resync();
        }
        match &r {
            Ok(()) => log(format!("Partie reprise, emplacement {slot}")),
            Err(e) => {
                log(format!("Reprise impossible, emplacement {slot} : {e}"));
                self.say(format!("{} : {e}", t("Impossible de reprendre", "Could not resume")));
            }
        }
        r.is_ok()
    }

    /// Multitap : celui que le jeu demande, aucun, ou un modèle imposé.
    fn apply_multitap(&mut self) {
        let base = self.game_expansion;
        let want = match self.cfg.get("multitap").unwrap_or("auto") {
            "non" if is_four(base) => Expansion::Standard,
            "nes" => Expansion::FourScore,
            "famicom" => Expansion::FamicomFour,
            _ => base,
        };
        if let Some(n) = self.session.as_mut().and_then(|s| s.game.nes_mut()) {
            if n.expansion != want {
                n.expansion = want;
            }
            log(format!("Accessoire : {want:?}"));
        }
    }

    // --- Commandes ---

    fn event(&mut self, e: Event) {
        match e {
            Event::Quit { .. } => self.quit = true,
            Event::DropFile { filename, .. } => {
                let p = PathBuf::from(filename);
                if p.is_dir() {
                    self.go_home();
                    self.add_folder(&p);
                } else if covers::is_image(&p) {
                    self.set_cover(&p);
                } else if library::is_patch(&p) {
                    self.add_patch(&p);
                } else {
                    self.start(&p, None);
                }
            }
            Event::JoyDeviceAdded { which, .. } => {
                if let Some(i) = self.input.plug(which, &self.cfg) {
                    let p = &self.input.pads[i];
                    let (name, known, player) = (p.name(), p.known(), p.player + 1);
                    if !known && self.screen == Screen::Home && self.popup.is_none() {
                        // Manette inconnue : on demande tout de suite ses boutons.
                        self.open_setup(i, false);
                    } else if !matches!(self.popup, Some(Popup::Pads { .. })) {
                        self.say(format!("{} {player} : {name}", t("Joueur", "Player")));
                    }
                }
            }
            Event::JoyDeviceRemoved { which, .. } => {
                if !self.input.unplug(which) {
                    return;
                }
                if matches!(self.popup, Some(Popup::Setup { .. })) {
                    self.popup = None;
                } else if self.screen == Screen::Playing {
                    self.pause();
                }
                self.say(t("Manette débranchée", "Gamepad disconnected"));
            }
            Event::Window { win_event, .. } => match win_event {
                WindowEvent::Close => self.quit = true,
                WindowEvent::DisplayChanged(_) => log_display(&self.g.cv),
                WindowEvent::FocusLost => log("Fenêtre en arrière-plan"),
                WindowEvent::FocusGained => log("Fenêtre au premier plan"),
                WindowEvent::Minimized if self.screen == Screen::Playing => self.pause(),
                _ => {}
            },
            Event::RenderTargetsReset { .. } => {
                log("Affichage : les images intermédiaires ont été perdues, je les redessine.");
                self.video.targets_lost();
            }
            Event::RenderDeviceReset { .. } => {
                log("Affichage : la carte graphique a été réinitialisée, je redessine tout.");
                self.g.lost();
                self.images.lost();
                self.pads.lost();
                if let Ok(v) = Video::new(&self.g, self.video.format) {
                    self.video = v;
                }
            }
            Event::MouseWheel { y, .. } if y != 0 => self.wheel(-y),
            Event::KeyUp { keycode: Some(Keycode::Tab), .. } => self.fast = false,
            Event::KeyDown { keycode: Some(k), keymod, repeat: false, .. } => self.key(k, keymod),
            Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. } if self.menus_open() => {
                let (x, y) = self.g.to_ui(x, y);
                if let Some((_, a)) = self.clicks.iter().rev().find(|(r, _)| r.has(x, y)) {
                    self.click(*a);
                }
            }
            _ => {}
        }
    }
    fn menus_open(&self) -> bool {
        self.screen != Screen::Playing || self.popup.is_some()
    }

    fn key(&mut self, k: Keycode, keymod: Mod) {
        let alt = keymod.intersects(Mod::LALTMOD | Mod::RALTMOD);
        let playing = self.screen == Screen::Playing;
        match k {
            Keycode::F11 => self.toggle_fullscreen(),
            Keycode::Return if alt => self.toggle_fullscreen(),
            Keycode::Tab => self.fast = playing,
            Keycode::F3 => self.toggle_stats(),
            Keycode::F5 if playing => self.save_slot(1),
            Keycode::F7 if playing => {
                self.load_slot(1);
            }
            Keycode::F8 => self.report_defect(),
            Keycode::Escape if playing => self.pause(),
            Keycode::Escape => self.nav(Nav::Back),
            _ if self.screen == Screen::Home && self.popup.is_none() && !alt => {
                // Taper une lettre saute au premier jeu qui commence par elle.
                let name = k.name();
                if name.len() == 1 && name.chars().all(char::is_alphanumeric) {
                    self.home.jump(&name.to_lowercase());
                }
            }
            _ => {}
        }
    }

    /// Règle l'écran sur la cadence du jeu, et le remet comme avant ensuite.
    /// Vrai si l'on vient d'en changer.
    fn tune_screen(&mut self) -> bool {
        // Pas à chaque essai d'une vitesse dans le menu du jeu : la télé s'éteindrait à chaque fois.
        if self.session.is_some() && self.screen != Screen::Playing {
            return false;
        }
        let window = self.g.cv.window();
        let on = self.cfg.flag("ecran_suit_le_jeu", true) && window.fullscreen_state() != FullscreenType::Off;
        let game = self.session.as_ref().filter(|_| on);
        let wanted = game.map(|s| if s.game.region() == Region::Ntsc { 60 } else { 50 });
        if wanted == self.tv_wanted {
            return false;
        }
        self.tv_wanted = wanted;
        let Some(fps) = wanted else {
            if std::mem::take(&mut self.tv_changed) {
                tv::restore();
            }
            return false;
        };
        let ((x, y), (w, h)) = (window.position(), window.size());
        // Refusé par le joueur une fois : on ne lui repropose pas avant qu'il recoupe l'option.
        let answer = format!("ecran_cache_{}hz", 2 * fps);
        let hidden = self.cfg.flag(&answer, true);
        let trusted = hidden && self.cfg.get(&answer).is_some();
        match tv::tune(fps, x + w as i32 / 2, y + h as i32 / 2, hidden) {
            tv::Tuning::Fine => {}
            tv::Tuning::Unavailable => log(format!("Écran : pas de {} Hz, fréquence gardée", 2 * fps)),
            tv::Tuning::Unsure(hz) if !trusted => {
                self.tv_changed = true;
                self.pacer.set_refresh(hz as f64);
                std::thread::sleep(Duration::from_millis(1500));
                self.pause();
                self.popup = Some(Popup::Screen { hz, answer, until: Instant::now() + Duration::from_secs(15) });
                return true;
            }
            tv::Tuning::Switched(hz) | tv::Tuning::Unsure(hz) => {
                self.tv_changed = true;
                self.pacer.set_refresh(hz as f64);
                // Une télé reste noire un moment : le jeu attend pour ne pas démarrer sans image.
                std::thread::sleep(Duration::from_millis(1500));
                self.say(format!("{} {hz} Hz", t("Écran réglé sur", "Screen set to")));
                if self.screen == Screen::Playing {
                    self.resume();
                }
                return true;
            }
        }
        false
    }
    /// Réponse à « Vois-tu l'image ? » ; sans réponse, c'est non.
    fn screen_answer(&mut self, yes: bool) {
        let Some(Popup::Screen { hz, answer, .. }) = self.popup.take() else { return };
        log(format!("Écran à {hz} Hz {}", if yes { "confirmé par le joueur" } else { "refusé ou sans réponse" }));
        self.cfg.set_flag(&answer, yes);
        if !yes {
            self.tv_changed = false;
            tv::restore();
            std::thread::sleep(Duration::from_millis(1500));
            self.say(t("Écran remis comme avant", "Screen back to normal"));
        }
        self.resume();
    }
    fn toggle_fullscreen(&mut self) {
        let w = self.g.cv.window_mut();
        let on = w.fullscreen_state() == FullscreenType::Off;
        let _ = w.set_fullscreen(if on { FullscreenType::Desktop } else { FullscreenType::Off });
        self.cfg.set_flag("plein_ecran", on);
        log_display(&self.g.cv);
    }
    fn toggle_stats(&mut self) {
        self.stats = !self.stats;
        self.cfg.set_flag("mesures", self.stats);
    }

    /// Transforme les boutons tenus en impulsions, avec répétition des flèches.
    fn navigate(&mut self, now: u32) {
        let pressed = now & !self.held;
        let released = self.held & !now;
        self.held = now;
        self.mute &= now;
        match self.popup {
            Some(Popup::Screen { until, .. }) if Instant::now() >= until => return self.screen_answer(false),
            Some(Popup::Setup { .. }) => return self.setup_step(),
            Some(Popup::Pads { .. }) => return self.pads_step(),
            _ => {}
        }
        if matches!(self.popup, Some(Popup::Keys { .. })) && self.keys_step() {
            return;
        }
        if pressed & MENU != 0 {
            self.select_armed = false;
            match self.screen {
                Screen::Playing => self.pause(),
                _ if self.popup.is_some() => self.nav(Nav::Back),
                Screen::Paused => self.go_home(),
                Screen::Home => {}
            }
            return;
        }
        if self.screen == Screen::Playing {
            self.fast_pad = now & FAST != 0;
            if pressed & SAVE != 0 {
                self.save_slot(self.slot());
            }
            if pressed & LOAD != 0 {
                self.load_slot(self.slot());
            }
            if pressed & REPORT != 0 {
                self.report_defect();
            }
            return;
        }
        if pressed & FAVOURITE != 0 {
            return self.nav(Nav::Favourite);
        }
        let select = BTN_SELECT as u32;
        if pressed & select != 0 {
            (self.select_armed, self.select_since) = (true, Instant::now());
        }
        // Tenu une seconde : le favori, pour les manettes qui n'ont que deux boutons.
        if self.select_armed && now & select != 0 && self.select_since.elapsed() > Duration::from_secs(1) {
            self.select_armed = false;
            return self.nav(Nav::Favourite);
        }
        if released & select != 0 && std::mem::take(&mut self.select_armed) {
            return self.nav(Nav::Select);
        }
        let arrows = (BTN_UP | BTN_DOWN | BTN_LEFT | BTN_RIGHT) as u32;
        let clock = Instant::now();
        let mut fire = pressed;
        if pressed & arrows != 0 {
            self.repeat_at = clock + Duration::from_millis(400);
        } else if now & arrows != 0 && clock >= self.repeat_at {
            self.repeat_at = clock + Duration::from_millis(110);
            fire |= now & arrows;
        }
        for (bit, nav) in [
            (BTN_UP, Nav::Up),
            (BTN_DOWN, Nav::Down),
            (BTN_LEFT, Nav::Left),
            (BTN_RIGHT, Nav::Right),
            (BTN_A, Nav::Ok),
            (BTN_START, Nav::Ok),
            (BTN_B, Nav::Back),
        ] {
            if fire & bit as u32 != 0 {
                return self.nav(nav);
            }
        }
    }

    fn nav(&mut self, n: Nav) {
        if self.popup.is_some() {
            self.popup_nav(n);
        } else if self.screen == Screen::Home {
            self.home_nav(n);
        } else if self.screen == Screen::Paused {
            self.pause_nav(n);
        }
    }
    fn wheel(&mut self, y: i32) {
        if self.popup.is_some() || self.screen == Screen::Paused {
            self.nav(if y > 0 { Nav::Down } else { Nav::Up });
        } else if self.screen == Screen::Home {
            self.home_wheel(y);
        }
    }
    fn click(&mut self, a: Act) {
        match a {
            Act::None => {}
            Act::Nav(n) => self.nav(n),
            Act::Close => self.nav(Nav::Back),
            Act::Menu(_) | Act::Shelf(_) | Act::Card(_) | Act::Thumb(_) | Act::Slot(_) | Act::Folder => self.home_click(a),
            _ => self.menu_click(a),
        }
    }

    // --- Jeu ---

    /// Note les à-coups : plus de deux battements d'écran entre deux images.
    fn watch(&mut self, dt: f64) {
        let expected = (1.0 / self.pacer.refresh()).max(1.0 / 61.0);
        if self.fast || self.fast_pad || dt < expected * 1.9 || Instant::now() < self.perf.quiet_until {
            return;
        }
        self.perf.hitches += 1;
        self.perf.worst = self.perf.worst.max(dt);
        // Un à-coup sur vingt au plus est détaillé quand ils se répètent.
        if self.perf.hitches <= 5 || self.perf.hitches % 20 == 0 {
            let ms = |s: f64| s * 1000.0;
            log(format!(
                "À-coup : {:.0} ms entre deux images (dessin {:.1} ms, attente de l'écran {:.1} ms, son d'avance {:.0} ms)",
                ms(dt), ms(self.last_draw.0), ms(self.last_draw.1), self.audio_level / RATE as f64 * 1000.0
            ));
        }
    }
    fn report_perf(&mut self) {
        let Some(s) = &self.session else { return };
        let secs = self.perf.since.elapsed().as_secs_f64();
        if self.perf.frames == 0 || secs < 2.0 {
            return;
        }
        log(format!(
            "Mesures sur {secs:.0} s : {:.2} images/s (console {:.2}), écran {:.2} Hz ({}), calcul {:.2} ms par image, {:.1} au pire, \
             {} à-coups{}, {} images rattrapées, {} coupures de son{}",
            self.perf.frames as f64 / secs,
            s.game.fps(),
            self.pacer.refresh(),
            if self.pacer.locked().is_some() { "calé" } else { "non calé" },
            self.perf.emu.0 / self.perf.frames as f64 * 1000.0,
            self.perf.emu.1 * 1000.0,
            self.perf.hitches,
            if self.perf.hitches > 0 { format!(" (jusqu'à {:.0} ms)", self.perf.worst * 1000.0) } else { String::new() },
            self.pacer.late.wrapping_sub(self.perf.late),
            self.perf.dry,
            s.game.lag().map_or(String::new(), |l| {
                format!(", {} ralentissements du jeu lui-même", l.saturating_sub(self.perf.lag))
            }),
        ));
        let quiet = self.perf.quiet_until;
        self.perf = Perf { lag: s.game.lag().unwrap_or(0), late: self.pacer.late, quiet_until: quiet, ..Perf::new() };
    }

    fn play(&mut self, dt: f64, mouse: (i32, i32, bool)) {
        let gun = self.gun(mouse);
        let Some(s) = &mut self.session else { return };
        let fast = self.fast || self.fast_pad;
        let frames = if fast { 6 } else { self.pacer.frames(dt) };
        // Remplissage de la file du son, lissé car la carte la vide par paquets.
        if let Some(a) = &self.audio {
            let queued = a.size() as f64 / FRAME_BYTES;
            self.audio_level += (queued - self.audio_level) * 0.05;
        }
        let trim = ((self.audio_level - AUDIO_AHEAD) / AUDIO_AHEAD * 0.01).clamp(-0.005, 0.005);
        s.game.set_speed(self.pacer.speed() * (1.0 + trim));

        let timing = self.cfg.flag("speedrun", false);
        let mut message = None;
        let mut sound = Vec::with_capacity(2048);
        for _ in 0..frames {
            for (i, b) in self.buttons.iter().enumerate() {
                let b = b & !self.mute & !COMMANDS;
                if self.pressed[i] != b {
                    self.pressed[i] = b;
                    self.input_memory.push_back((self.frame_no, i, b));
                }
            }
            if let Some(n) = s.game.nes_mut() {
                n.pads = self.pressed.map(|b| b as u8);
                n.gun = gun;
            }
            let begin = Instant::now();
            if let Err(e) = s.game.run_frame(&self.pressed, &mut sound) {
                return self.game_stopped(e);
            }
            let took = begin.elapsed().as_secs_f64();
            self.perf.emu.0 += took;
            self.perf.emu.1 = self.perf.emu.1.max(took);
            self.frame_no += 1;
            if let (Some(r), Some(n)) = (self.run.as_mut().filter(|_| timing), s.game.nes()) {
                message = r.frame(n).or(message);
            }
        }
        self.perf.frames += frames;
        if let Some(n) = s.game.nes().filter(|n| n.cpu.jammed && !self.jam_said) {
            self.jam_said = true;
            log(format!("Le processeur du jeu s'est bloqué, adresse {:04X}, image {}", n.cpu.pc, self.frame_no));
        }
        let old = self.frame_no.saturating_sub(MEMORY_SECONDS as u64 * 60);
        while self.input_memory.front().is_some_and(|m| m.0 < old) {
            self.input_memory.pop_front();
        }
        self.sound_memory.extend(&sound);
        let extra = self.sound_memory.len().saturating_sub(2 * MEMORY_SECONDS * RATE as usize);
        self.sound_memory.drain(..extra);

        if let Some(a) = &self.audio {
            let queued = a.size() as f64 / FRAME_BYTES;
            if queued > 4.0 * AUDIO_AHEAD {
                // Le PC s'est figé : on repart sans traîner de retard.
                a.clear();
                self.audio_level = AUDIO_AHEAD;
            }
            if frames > 0 && queued < AUDIO_AHEAD / 8.0 {
                // La file est presque vide : un court silence vaut mieux que des craquements répétés.
                let _ = a.queue_audio(&vec![0.0; 2 * (AUDIO_AHEAD - queued) as usize]);
                self.audio_level = AUDIO_AHEAD;
                self.perf.dry += 1;
            }
            if frames > 0 && !(fast && queued > AUDIO_AHEAD) {
                let gain = (self.volume as f32 / 100.0).powi(2) * 1.3;
                sound.iter_mut().for_each(|v| *v = (*v * gain).clamp(-1.0, 1.0));
                let _ = a.queue_audio(&sound);
            }
        }
        if frames > 0 {
            let pixels = s.game.pixels(&self.palette);
            if let Err(e) = self.video.upload(&self.g, s.game.format(), pixels.into_iter()) {
                log(format!("Image du jeu perdue : {e}"));
            }
        }
        if let Some(m) = message {
            self.say(m);
        }
        self.update_panel();
        self.fps_count.0 += frames;
        let secs = self.fps_count.1.elapsed().as_secs_f64();
        if secs >= 1.0 {
            self.fps_count = (0, Instant::now(), self.fps_count.0 as f64 / secs);
            self.pacer.set_refresh(refresh_rate(self.g.cv.window()));
        }
        if self.perf.since.elapsed() > Duration::from_secs(60) {
            self.report_perf();
        }
        if self.flush_at.elapsed() > Duration::from_secs(5) {
            self.flush();
        }
    }

    /// Le moteur a planté : le jeu est quitté sans remplacer la dernière partie gardée.
    fn game_stopped(&mut self, why: String) {
        log(format!("PLANTAGE du jeu à l'image {} : {why}", self.frame_no));
        self.frame_no = 0;
        self.go_home();
        self.say(format!("{} : {why}", t("Le jeu s'est arrêté", "The game stopped")));
    }

    /// Les panneaux lisent la mémoire du jeu dix fois par seconde, plus souvent quand ils bougent.
    fn update_panel(&mut self) {
        let (Some(p), Some(s)) = (&mut self.panel, &self.session) else { return };
        let wait = if p.animated() { 33 } else { 100 };
        if self.panel_at.elapsed() >= Duration::from_millis(wait) {
            self.panel_at = Instant::now();
            self.panel_on = s.game.nes().is_some_and(|n| p.update(n, &self.palette, &mut self.cfg));
            self.video.panel_stale = true;
        }
    }

    /// Pistolet : la souris vise, le clic gauche tire.
    fn gun(&self, (x, y, trigger): (i32, i32, bool)) -> Gun {
        let ((w, h), (lw, lh)) = (self.g.size(), self.g.cv.window().size());
        // La souris est donnée en points de fenêtre, l'image en pixels.
        let (x, y) = (x as f32 * w / lw.max(1) as f32, y as f32 * h / lh.max(1) as f32);
        let r = video::Mode::of(&self.cfg).picture(w, h, Format::NES);
        let pos = r.has(x, y).then(|| {
            (((x - r.x) / r.w * Format::NES.w as f32) as u16, ((y - r.y) / r.h * Format::NES.h as f32) as u16)
        });
        Gun { pos, trigger }
    }

    /// Range tout ce qui permet de revoir le problème : image, son, boutons et partie.
    fn report_defect(&mut self) {
        let (image, size) = self.frame_rgba();
        let Some(s) = &mut self.session else {
            log("Défaut signalé par le joueur sur l'accueil.");
            return self.say(t("Noté dans le journal", "Written in the log"));
        };
        log(format!("DÉFAUT signalé par le joueur : {}, image {}", s.title, self.frame_no));
        let mut notes = format!(
            "{}\n{}, empreinte {:08X}, {}\nImage {}\n",
            s.title, s.console.name(), s.id, hz(s.game.region()), self.frame_no
        );
        if let Some(n) = s.game.nes() {
            let c = &n.cpu;
            notes += &format!("Circuit {}, accessoire {:?}\n", s.mapper, n.expansion);
            notes += &format!("Processeur : PC {:04X} A {:02X} X {:02X} Y {:02X} SP {:02X} P {:02X}\n", c.pc, c.a, c.x, c.y, c.sp, c.p);
        }
        notes += &format!(
            "Images/s : {:.1}, écran {:.2} Hz, son d'avance {:.0} ms\n",
            self.fps_count.2, self.pacer.refresh(), self.audio_level / RATE as f64 * 1000.0
        );
        for p in &self.input.pads {
            notes += &format!("Manette : {}\n", p.details());
        }
        notes += &format!("\nBoutons des {MEMORY_SECONDS} dernières secondes :\n");
        for (f, player, b) in &self.input_memory {
            notes += &format!("image {f} (il y a {}), joueur {} : {}\n", self.frame_no - f, player + 1, input::names(*b));
        }
        let sound = self.sound_memory.iter().copied().collect();
        let name = journal::report(journal::Report { notes, image, size, sound, state: s.game.save_state() });
        match name {
            Some(n) => self.say(format!("{} : {n}", t("Défaut enregistré", "Problem saved"))),
            None => self.say(t("Défaut non enregistré", "Problem not saved")),
        }
    }

    // --- Dessin ---

    fn draw(&mut self, dt: f64) {
        self.clicks.clear();
        self.images.poll(&self.g);
        self.g.clip(None);
        self.g.cv.set_draw_color(sdl2::pixels::Color::BLACK);
        self.g.cv.clear();
        if self.screen == Screen::Home {
            self.home_tick(dt);
            self.draw_home();
        } else {
            self.draw_game();
            if self.screen == Screen::Paused && self.popup.is_none() {
                self.draw_pause();
            }
        }
        if self.popup.is_some() {
            self.draw_popup();
        }
        if self.stats && self.screen != Screen::Home {
            self.draw_stats();
        }
        self.draw_toast();
    }

    fn draw_toast(&mut self) {
        let Some((text, at)) = self.toast.take() else { return };
        if at.elapsed() > Duration::from_millis(3500) {
            return;
        }
        let (w, _) = self.g.ui_view();
        let lines = gfx::wrap(&text, ((w - 100.0) / 13.0) as usize, 3);
        let wide = lines.iter().map(|l| gfx::width(l, 13.0)).fold(0.0, f32::max) + 48.0;
        // En jeu, tout en haut pour ne pas cacher le menu.
        let y = if self.screen == Screen::Home { home::TOP + 14.0 } else { 6.0 };
        let r = R::new((w - wide) / 2.0, y, wide, 24.0 + lines.len() as f32 * 20.0);
        self.g.round(r, 22.0, gfx::DARK);
        for (i, l) in lines.iter().enumerate() {
            self.g.center(l, w / 2.0, r.y + 15.0 + i as f32 * 20.0, 13.0, gfx::WHITE);
        }
        self.toast = Some((text, at));
    }

    /// De quoi savoir d'où vient un ralentissement : du jeu, du PC ou de l'écran.
    fn draw_stats(&mut self) {
        let Some(s) = &self.session else { return };
        let screen = match self.pacer.locked() {
            Some(1) => t("calé", "locked").to_string(),
            Some(k) => format!("1/{k}"),
            None => t("libre", "free").to_string(),
        };
        let mut lines = vec![
            format!("{} {:.1}/{:.2}", t("JEU", "GAME"), self.fps_count.2, s.game.fps()),
            format!("{} {:.2} Hz {screen}", t("ÉCRAN", "SCREEN"), self.pacer.refresh()),
            format!("{} {:.0} ms", t("SON", "SOUND"), self.audio_level / RATE as f64 * 1000.0),
            format!("{} {}", t("RETARDS DU PC", "PC DELAYS"), self.pacer.late),
        ];
        lines.extend(s.game.lag().map(|l| format!("{} {l}", t("LENTEURS DU JEU", "GAME LAG"))));
        self.g.ui_view();
        let wide = lines.iter().map(|l| gfx::width(l, 9.0)).fold(0.0, f32::max);
        self.g.fill(R::new(0.0, 0.0, wide + 20.0, 16.0 + lines.len() as f32 * 15.0), 0xD014_161C);
        for (i, l) in lines.iter().enumerate() {
            self.g.text(l, 10.0, 10.0 + i as f32 * 15.0, 9.0, gfx::WHITE);
        }
    }
}
