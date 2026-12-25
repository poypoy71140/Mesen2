//! PoypoyNES : la fenêtre, les menus et la boucle de jeu.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod input;
mod library;
mod pacer;
mod ui;

use config::Config;
use input::{Input, Raw, MENU, SETUP};
use library::{Entry, Session, SLOTS};
use nes_core::nes::*;
use nes_core::ppu::{HEIGHT, WIDTH};
use nes_core::{palette, Region};
use pacer::Pacer;
use sdl2::audio::{AudioQueue, AudioSpecDesired};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::{Keycode, Mod};
use sdl2::mouse::MouseButton;
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{Canvas, Texture, TextureCreator};
use sdl2::video::{FullscreenType, Window, WindowContext};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ui::{fill, Ui, ACCENT, BACK, BAR, DIM, INK};

const RATE: i32 = 48_000;
/// Son gardé d'avance : assez pour ne jamais craquer, assez peu pour rester réactif.
const AUDIO_AHEAD: f64 = 2_400.0;

enum Screen {
    Library,
    Playing,
    Paused,
    /// Réglage de la manette : place de la manette, réponses déjà données, attente du relâchement.
    PadSetup { pad: usize, map: Vec<Raw>, wait: bool },
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Resume,
    Save(usize),
    Load(usize),
    Region,
    Disk,
    Reset,
    Fullscreen,
    Volume,
    Stats,
    Pad,
    Quit,
}

/// Une impulsion de navigation, venue du clavier ou d'une manette.
#[derive(Clone, Copy, PartialEq)]
enum Nav {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
}

struct App {
    cfg: Config,
    ui: Ui,
    input: Input,
    creator: TextureCreator<WindowContext>,
    frame_tex: Texture,
    big_tex: Option<(u32, Texture)>,
    palette: [u32; 512],
    audio: Option<AudioQueue<f32>>,
    audio_level: f64,
    pacer: Pacer,
    screen: Screen,
    games: Vec<Entry>,
    /// Rang du jeu choisi ; le tout dernier rang est « Choisir un autre dossier ».
    sel: usize,
    menu_sel: usize,
    session: Option<Session>,
    toast: Option<(String, Instant)>,
    held: u16,
    repeat_at: Instant,
    /// Boutons restés enfoncés depuis un menu : ignorés par le jeu jusqu'au relâchement.
    mute: u16,
    flush_at: Instant,
    volume: u32,
    stats: bool,
    fast: bool,
    fps_count: (u32, Instant, f64),
    lag_seen: u64,
    quit: bool,
}

fn main() {
    if let Err(e) = run() {
        let _ = sdl2::messagebox::show_simple_message_box(
            sdl2::messagebox::MessageBoxFlag::ERROR,
            "PoypoyNES",
            &format!("PoypoyNES n'a pas pu démarrer : {e}"),
            None,
        );
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    for (k, v) in [
        ("SDL_WINDOWS_DPI_AWARENESS", "permonitorv2"),
        // Manettes Switch, y compris les NES sans fil, lues directement.
        ("SDL_JOYSTICK_HIDAPI", "1"),
        ("SDL_JOYSTICK_HIDAPI_SWITCH", "1"),
        ("SDL_JOYSTICK_HIDAPI_JOY_CONS", "1"),
        ("SDL_JOYSTICK_HIDAPI_NINTENDO_CLASSIC", "1"),
        ("SDL_JOYSTICK_THREAD", "1"),
    ] {
        sdl2::hint::set(k, v);
    }
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let window = video
        .window("PoypoyNES", 960, 720)
        .position_centered()
        .resizable()
        .allow_highdpi()
        .build()
        .map_err(|e| e.to_string())?;
    let refresh = refresh_rate(&window);
    let mut cv = window.into_canvas().present_vsync().build().map_err(|e| e.to_string())?;
    let _ = cv.window_mut().set_minimum_size(480, 360);
    let creator = cv.texture_creator();
    // Lissage choisi à la création de chaque texture : aucun pour l'image brute du jeu.
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");
    let frame_tex = creator
        .create_texture_streaming(PixelFormatEnum::ARGB8888, WIDTH as u32, HEIGHT as u32)
        .map_err(|e| e.to_string())?;
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
    let audio = sdl.audio().ok().and_then(|a| {
        let want = AudioSpecDesired { freq: Some(RATE), channels: Some(1), samples: Some(512) };
        a.open_queue::<f32, _>(None, &want).ok()
    });

    let cfg = Config::open();
    let now = Instant::now();
    let volume = cfg.get("volume").and_then(|v| v.parse().ok()).unwrap_or(80).min(100);
    let mut app = App {
        ui: Ui::new(cv.texture_creator()),
        input: Input::new(sdl.joystick()?, sdl.game_controller()?),
        creator,
        frame_tex,
        big_tex: None,
        palette: palette::table(),
        audio,
        audio_level: AUDIO_AHEAD,
        pacer: Pacer::new(60.0988, refresh),
        screen: Screen::Library,
        games: Vec::new(),
        sel: 0,
        menu_sel: 0,
        session: None,
        toast: None,
        held: 0,
        repeat_at: now,
        mute: 0,
        flush_at: now,
        volume,
        stats: cfg.flag("mesures", false),
        fast: false,
        fps_count: (0, now, 0.0),
        lag_seen: 0,
        quit: false,
        cfg,
    };
    app.find_folder();
    if app.cfg.flag("plein_ecran", false) {
        let _ = cv.window_mut().set_fullscreen(FullscreenType::Desktop);
    }
    if let Some(p) = std::env::args_os().nth(1) {
        app.start(Path::new(&p));
    }

    let mut pump = sdl.event_pump()?;
    let mut last = Instant::now();
    while !app.quit {
        for e in pump.poll_iter() {
            app.event(e, &mut cv);
        }
        let buttons = app.input.read(&pump.keyboard_state());
        app.navigate(buttons[0] | buttons[1], &mut cv);

        let now = Instant::now();
        let dt = (now - last).as_secs_f64();
        last = now;
        if matches!(app.screen, Screen::Playing) {
            let mouse = pump.mouse_state();
            app.play(dt, buttons, (mouse.x(), mouse.y(), mouse.left()), &cv);
        }
        app.draw(&mut cv);
        cv.present();
        // Sans synchronisation verticale (ou fenêtre cachée), ne pas occuper le PC pour rien.
        if now.elapsed() < Duration::from_millis(2) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    app.leave_game();
    Ok(())
}

/// Fréquence de l'écran où se trouve la fenêtre.
fn refresh_rate(w: &Window) -> f64 {
    let mode = w.display_index().and_then(|i| w.subsystem().current_display_mode(i));
    mode.map_or(60, |m| m.refresh_rate) as f64
}

/// Le plus grand rectangle 4/3 dans la fenêtre : toute l'image du jeu, sans rien couper.
fn picture(w: i32, h: i32) -> Rect {
    let (pw, ph) = if w * 3 > h * 4 { (h * 4 / 3, h) } else { (w, w * 3 / 4) };
    Rect::new((w - pw) / 2, (h - ph) / 2, pw.max(1) as u32, ph.max(1) as u32)
}

impl App {
    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    // --- Bibliothèque ---

    fn find_folder(&mut self) {
        let own = self.cfg.get("dossier_jeux").map(PathBuf::from).filter(|p| p.is_dir());
        let from_mesen = || {
            let d = config::mesen_dir()?;
            config::mesen_setting(&d, "GameFolder").map(PathBuf::from).filter(|p| p.is_dir())
        };
        if let Some(dir) = own.or_else(from_mesen) {
            self.open_folder(&dir);
        }
    }
    fn open_folder(&mut self, dir: &Path) {
        self.games = library::scan(dir);
        self.cfg.set("dossier_jeux", dir.display());
        let last = self.cfg.get("dernier_jeu").map(PathBuf::from);
        self.sel = self.games.iter().position(|g| Some(&g.path) == last.as_ref()).unwrap_or(0);
    }
    #[cfg(windows)]
    fn ask_folder(&mut self) {
        let mut d = rfd::FileDialog::new().set_title("Dossier de tes jeux NES");
        if let Some(p) = self.cfg.get("dossier_jeux") {
            d = d.set_directory(p);
        }
        if let Some(p) = d.pick_folder() {
            self.open_folder(&p);
        }
    }
    #[cfg(not(windows))]
    fn ask_folder(&mut self) {
        self.say("Glisse un dossier de jeux sur la fenêtre");
    }

    fn start(&mut self, path: &Path) {
        self.leave_game();
        match Session::load(&self.cfg, path, RATE as f64) {
            Ok(s) => {
                self.cfg.set("dernier_jeu", path.display());
                self.pacer.set_fps(s.nes.region.fps());
                if let Some(n) = &s.notice {
                    self.toast = Some((n.clone(), Instant::now()));
                }
                self.lag_seen = 0;
                self.session = Some(s);
                self.menu_sel = 0;
                self.resume();
            }
            Err(e) => self.say(format!("Ce jeu ne démarre pas : {e}")),
        }
    }
    fn leave_game(&mut self) {
        self.flush();
        self.session = None;
        if let Some(a) = &self.audio {
            a.pause();
            a.clear();
        }
    }
    fn flush(&mut self) {
        self.flush_at = Instant::now();
        if let Some(Err(e)) = self.session.as_mut().map(Session::flush) {
            self.say(e);
        }
    }
    fn resume(&mut self) {
        self.screen = Screen::Playing;
        self.mute = self.held;
        self.fps_count = (0, Instant::now(), 0.0);
        self.pacer.set_fps(self.session.as_ref().map_or(60.0, |s| s.nes.region.fps()));
        if let Some(a) = &self.audio {
            a.clear();
            let _ = a.queue_audio(&vec![0.0; AUDIO_AHEAD as usize]);
            a.resume();
        }
        self.audio_level = AUDIO_AHEAD;
    }
    fn pause(&mut self) {
        self.screen = Screen::Paused;
        self.flush();
        if let Some(a) = &self.audio {
            a.pause();
        }
    }

    // --- Commandes ---

    fn event(&mut self, e: Event, cv: &mut Canvas<Window>) {
        match e {
            Event::Quit { .. } => self.quit = true,
            Event::DropFile { filename, .. } => {
                let p = PathBuf::from(filename);
                if p.is_dir() {
                    self.leave_game();
                    self.screen = Screen::Library;
                    self.open_folder(&p);
                } else {
                    self.start(&p);
                }
            }
            Event::JoyDeviceAdded { which, .. } => {
                if let Some(i) = self.input.plug(which, &self.cfg) {
                    let p = &self.input.pads[i];
                    let (name, known) = (p.name(), p.known());
                    if known {
                        self.say(format!("Manette du joueur {} : {name}", i.min(1) + 1));
                    } else if matches!(self.screen, Screen::Library) {
                        // Manette inconnue : on demande tout de suite ses boutons.
                        self.screen = Screen::PadSetup { pad: i, map: Vec::new(), wait: true };
                    } else {
                        self.say(format!("Nouvelle manette : {name} (menu, « Régler la manette »)"));
                    }
                }
            }
            Event::JoyDeviceRemoved { which, .. } => {
                self.input.unplug(which);
                if matches!(self.screen, Screen::PadSetup { .. }) {
                    self.close_setup();
                } else if matches!(self.screen, Screen::Playing) {
                    self.pause();
                }
                self.say("Manette débranchée");
            }
            Event::Window { win_event: WindowEvent::Close, .. } => self.quit = true,
            Event::MouseWheel { y, .. } if matches!(self.screen, Screen::Library) => self.scroll(-y * 3),
            Event::KeyUp { keycode: Some(Keycode::Tab), .. } => self.fast = false,
            Event::KeyDown { keycode: Some(k), keymod, repeat, .. } => self.key(k, keymod, repeat, cv),
            Event::MouseButtonDown { mouse_btn: MouseButton::Left, clicks: 2, .. }
                if matches!(self.screen, Screen::Library) =>
            {
                self.nav(Nav::Ok, cv)
            }
            _ => {}
        }
    }

    fn key(&mut self, k: Keycode, keymod: Mod, repeat: bool, cv: &mut Canvas<Window>) {
        if repeat {
            return;
        }
        let alt = keymod.intersects(Mod::LALTMOD | Mod::RALTMOD);
        match k {
            Keycode::F11 => return self.toggle_fullscreen(cv),
            Keycode::Return if alt => return self.toggle_fullscreen(cv),
            Keycode::Tab => self.fast = matches!(self.screen, Screen::Playing),
            Keycode::F3 => self.toggle_stats(),
            Keycode::F5 if matches!(self.screen, Screen::Playing) => self.save_slot(0),
            Keycode::F7 if matches!(self.screen, Screen::Playing) => {
                self.load_slot(0);
            }
            Keycode::Escape => match self.screen {
                Screen::Playing => self.pause(),
                Screen::PadSetup { .. } => self.close_setup(),
                _ => self.nav(Nav::Back, cv),
            },
            _ => {}
        }
        // Dans la liste, taper une lettre saute au premier jeu qui commence par elle.
        if matches!(self.screen, Screen::Library) && !alt {
            let name = k.name();
            if name.len() == 1 && name.chars().all(char::is_alphanumeric) {
                let c = name.to_lowercase();
                let after = |i: &usize| self.games[*i].name.to_lowercase().starts_with(&c);
                let n = self.games.len();
                if let Some(i) = (self.sel + 1..n).chain(0..n.min(self.sel + 1)).find(after) {
                    self.sel = i;
                }
            }
        }
    }

    fn toggle_fullscreen(&mut self, cv: &mut Canvas<Window>) {
        let on = cv.window().fullscreen_state() == FullscreenType::Off;
        let _ = cv.window_mut().set_fullscreen(if on { FullscreenType::Desktop } else { FullscreenType::Off });
        self.cfg.set_flag("plein_ecran", on);
    }
    fn toggle_stats(&mut self) {
        self.stats = !self.stats;
        self.cfg.set_flag("mesures", self.stats);
    }

    /// Transforme les boutons tenus en impulsions, avec répétition des flèches.
    fn navigate(&mut self, now: u16, cv: &mut Canvas<Window>) {
        let pressed = now & !self.held;
        self.held = now;
        self.mute &= now;
        if let Screen::PadSetup { .. } = self.screen {
            return self.setup_step();
        }
        if pressed & MENU != 0 {
            match self.screen {
                Screen::Playing => self.pause(),
                Screen::Paused => self.nav(Nav::Back, cv),
                _ => {}
            }
            return;
        }
        if matches!(self.screen, Screen::Playing) {
            return;
        }
        let arrows = (BTN_UP | BTN_DOWN | BTN_LEFT | BTN_RIGHT) as u16;
        let clock = Instant::now();
        let mut fire = pressed;
        if pressed & arrows != 0 {
            self.repeat_at = clock + Duration::from_millis(400);
        } else if now & arrows != 0 && clock >= self.repeat_at {
            self.repeat_at = clock + Duration::from_millis(60);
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
            if fire & bit as u16 != 0 {
                return self.nav(nav, cv);
            }
        }
    }

    fn scroll(&mut self, by: i32) {
        self.sel = (self.sel as i32 + by).clamp(0, self.games.len() as i32) as usize;
    }

    fn nav(&mut self, n: Nav, cv: &mut Canvas<Window>) {
        match self.screen {
            Screen::Library => match n {
                Nav::Up if self.sel == 0 => self.sel = self.games.len(),
                Nav::Down if self.sel == self.games.len() => self.sel = 0,
                Nav::Up => self.scroll(-1),
                Nav::Down => self.scroll(1),
                Nav::Left => self.scroll(-10),
                Nav::Right => self.scroll(10),
                Nav::Ok => match self.games.get(self.sel) {
                    Some(g) => {
                        let p = g.path.clone();
                        self.start(&p)
                    }
                    None => self.ask_folder(),
                },
                Nav::Back => {}
            },
            Screen::Paused => {
                let items = self.items();
                let at = self.menu_sel.min(items.len() - 1);
                match n {
                    Nav::Up => self.menu_sel = (at + items.len() - 1) % items.len(),
                    Nav::Down => self.menu_sel = (at + 1) % items.len(),
                    Nav::Back => self.resume(),
                    Nav::Left => self.act(items[at], -1, cv),
                    Nav::Right => self.act(items[at], 1, cv),
                    Nav::Ok => self.act(items[at], 0, cv),
                }
            }
            _ => {}
        }
    }

    // --- Menu de pause ---

    fn items(&self) -> Vec<Item> {
        let slot = self.slot();
        let mut v = vec![Item::Resume, Item::Save(slot), Item::Load(slot), Item::Region];
        if self.session.as_ref().is_some_and(|s| s.nes.cart.mapper.disk_sides() > 0) {
            v.push(Item::Disk);
        }
        v.extend([Item::Fullscreen, Item::Volume, Item::Stats]);
        if !self.input.pads.is_empty() {
            v.push(Item::Pad);
        }
        v.extend([Item::Reset, Item::Quit]);
        v
    }
    fn slot(&self) -> usize {
        self.cfg.get("emplacement").and_then(|v| v.parse().ok()).unwrap_or(0).min(SLOTS - 1)
    }

    /// `dir` : 0 = validé, -1 / +1 = flèche gauche / droite.
    fn act(&mut self, item: Item, dir: i32, cv: &mut Canvas<Window>) {
        let step = |v: usize, n: usize| (v as i32 + if dir == 0 { 1 } else { dir }).rem_euclid(n as i32) as usize;
        match item {
            Item::Save(s) | Item::Load(s) if dir != 0 => self.cfg.set("emplacement", step(s, SLOTS)),
            Item::Region => self.change_region(dir),
            Item::Disk => {
                let Some(s) = &mut self.session else { return };
                let m = &mut s.nes.cart.mapper;
                let n = m.disk_sides();
                let next = step(m.disk_side().map_or(n, |x| x), n + 1);
                m.set_disk_side((next < n).then_some(next));
            }
            Item::Volume => {
                let v = self.volume as i32 + if dir < 0 { -10 } else { 10 };
                self.volume = if dir == 0 && v > 100 { 0 } else { v.clamp(0, 100) as u32 };
                self.cfg.set("volume", self.volume);
            }
            Item::Fullscreen => self.toggle_fullscreen(cv),
            Item::Stats => self.toggle_stats(),
            _ if dir != 0 => {}
            Item::Resume => self.resume(),
            Item::Save(s) => {
                self.save_slot(s);
                self.resume();
            }
            Item::Load(s) => {
                if self.load_slot(s) {
                    self.resume();
                }
            }
            Item::Reset => {
                if let Some(s) = &mut self.session {
                    s.nes.reset();
                }
                self.resume();
            }
            Item::Pad => self.screen = Screen::PadSetup { pad: 0, map: Vec::new(), wait: true },
            Item::Quit => {
                self.leave_game();
                self.screen = Screen::Library;
            }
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
        let next = (now + if dir < 0 { 2 } else { 1 }) % 3;
        let key = format!("region.{:08X}", s.id);
        let r = match next {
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
        s.nes.set_region(r);
    }
    fn save_slot(&mut self, slot: usize) {
        let Some(s) = &mut self.session else { return };
        let r = s.save_slot(slot);
        self.say(r.map_or_else(|e| e, |_| format!("Partie enregistrée dans l'emplacement {}", slot + 1)));
    }
    fn load_slot(&mut self, slot: usize) -> bool {
        let Some(s) = &mut self.session else { return false };
        let r = s.load_slot(slot);
        let ok = r.is_ok();
        self.pacer.set_fps(s.nes.region.fps());
        self.say(r.map_or_else(|e| format!("Impossible de reprendre : {e}"), |_| format!("Emplacement {} repris", slot + 1)));
        ok
    }

    // --- Réglage de la manette ---

    fn close_setup(&mut self) {
        self.screen = if self.session.is_some() { Screen::Paused } else { Screen::Library };
    }
    fn setup_step(&mut self) {
        let Screen::PadSetup { pad, map, wait } = &mut self.screen else { return };
        let Some(p) = self.input.pads.get(*pad) else { return self.close_setup() };
        match p.any() {
            None => *wait = false,
            Some(r) if !*wait && !map.contains(&r) => {
                map.push(r);
                *wait = true;
            }
            _ => {}
        }
        if map.len() == SETUP.len() {
            let (i, map) = (*pad, std::mem::take(map));
            self.input.customize(i, map, &mut self.cfg);
            self.say("Manette réglée");
            self.close_setup();
        }
    }

    // --- Jeu ---

    fn play(&mut self, dt: f64, buttons: [u16; 2], mouse: (i32, i32, bool), cv: &Canvas<Window>) {
        let Some(s) = &mut self.session else { return };
        let frames = if self.fast { 6 } else { self.pacer.frames(dt) };
        // Remplissage de la file du son, lissé car la carte la vide par paquets.
        if let Some(a) = &self.audio {
            let queued = a.size() as f64 / 4.0;
            self.audio_level += (queued - self.audio_level) * 0.05;
        }
        let trim = ((self.audio_level - AUDIO_AHEAD) / AUDIO_AHEAD * 0.01).clamp(-0.005, 0.005);
        s.nes.apu.blip.set_speed(self.pacer.speed() * (1.0 + trim));

        let mut sound = Vec::with_capacity(2048);
        for _ in 0..frames {
            s.nes.pads[0] = (buttons[0] & !self.mute) as u8;
            s.nes.pads[1] = (buttons[1] & !self.mute) as u8;
            s.nes.gun = gun(cv, mouse);
            s.nes.run_frame();
            s.nes.apu.blip.read(&mut sound);
        }
        if let Some(a) = &self.audio {
            let queued = a.size() as f64 / 4.0;
            if queued > 4.0 * AUDIO_AHEAD {
                // Le PC s'est figé : on repart sans traîner de retard.
                a.clear();
                self.audio_level = AUDIO_AHEAD;
            }
            if frames > 0 && queued < AUDIO_AHEAD / 8.0 {
                // La file est presque vide : un court silence vaut mieux que des craquements répétés.
                let _ = a.queue_audio(&vec![0.0; (AUDIO_AHEAD - queued) as usize]);
                self.audio_level = AUDIO_AHEAD;
            }
            if frames > 0 && !(self.fast && queued > AUDIO_AHEAD) {
                let gain = (self.volume as f32 / 100.0).powi(2) * 1.3;
                sound.iter_mut().for_each(|v| *v = (*v * gain).clamp(-1.0, 1.0));
                let _ = a.queue_audio(&sound);
            }
        }
        if frames > 0 {
            let pal = &self.palette;
            let frame = s.nes.frame();
            let _ = self.frame_tex.with_lock(None, |buf: &mut [u8], pitch: usize| {
                for (row, line) in frame.chunks_exact(WIDTH).zip(buf.chunks_mut(pitch)) {
                    for (p, out) in row.iter().zip(line.chunks_exact_mut(4)) {
                        out.copy_from_slice(&(pal[*p as usize] | 0xFF00_0000).to_ne_bytes());
                    }
                }
            });
        }
        self.fps_count.0 += frames;
        let t = self.fps_count.1.elapsed().as_secs_f64();
        if t >= 1.0 {
            self.fps_count = (0, Instant::now(), self.fps_count.0 as f64 / t);
            self.pacer.set_refresh(refresh_rate(cv.window()));
        }
        if self.flush_at.elapsed() > Duration::from_secs(5) {
            self.flush();
        }
    }

    // --- Dessin ---

    fn draw(&mut self, cv: &mut Canvas<Window>) {
        cv.set_draw_color(if matches!(self.screen, Screen::Library | Screen::PadSetup { .. }) { BACK } else { Color::BLACK });
        cv.clear();
        let (w, h) = cv.output_size().map_or((960, 720), |(w, h)| (w as i32, h as i32));
        let u = (h.min(w * 3 / 4) as f32 / 36.0).max(10.0) as u32;
        match &self.screen {
            Screen::Library => self.draw_library(cv, w, h, u),
            Screen::Playing => {
                self.draw_game(cv, w, h);
                if self.stats {
                    self.draw_stats(cv, u);
                }
            }
            Screen::Paused => {
                self.draw_game(cv, w, h);
                self.draw_menu(cv, w, h, u);
            }
            Screen::PadSetup { .. } => self.draw_setup(cv, w, h, u),
        }
        if let Some((text, at)) = self.toast.take() {
            if at.elapsed() < Duration::from_secs(4) {
                let size = u * 4 / 5;
                let lines = self.ui.wrap(&text, size, w * 4 / 5);
                let tall = lines.len() as i32 * size as i32 * 3 / 2 + u as i32;
                let wide = lines.iter().map(|l| self.ui.width(l, size)).max().unwrap_or(0) + 2 * u as i32;
                let top = h - tall - 3 * u as i32;
                fill(cv, (w - wide) / 2, top, wide, tall, BAR);
                for (i, l) in lines.iter().enumerate() {
                    self.ui.text_center(cv, w / 2, top + u as i32 / 2 + i as i32 * size as i32 * 3 / 2, size, INK, l);
                }
                self.toast = Some((text, at));
            }
        }
    }

    /// Agrandit d'abord d'un facteur entier sans lisser, puis ajuste à la taille finale :
    /// les pixels restent nets et tous de la même largeur.
    fn draw_game(&mut self, cv: &mut Canvas<Window>, w: i32, h: i32) {
        let dest = picture(w, h);
        let k = dest.height().div_ceil(HEIGHT as u32).clamp(1, 8);
        if self.big_tex.as_ref().map(|b| b.0) != Some(k) {
            let t = self.creator.create_texture_target(PixelFormatEnum::ARGB8888, WIDTH as u32 * k, HEIGHT as u32 * k);
            self.big_tex = t.ok().map(|t| (k, t));
        }
        let src = &self.frame_tex;
        if let Some((_, big)) = &mut self.big_tex {
            let _ = cv.with_texture_canvas(big, |c| {
                let _ = c.copy(src, None, None);
            });
            let _ = cv.copy(big, None, dest);
        } else {
            let _ = cv.copy(src, None, dest);
        }
    }

    fn draw_library(&mut self, cv: &mut Canvas<Window>, w: i32, h: i32, u: u32) {
        let g = u as i32;
        self.ui.text(cv, 2 * g, g * 3 / 2, u * 3 / 2, INK, "PoypoyNES");
        let count = match self.games.len() {
            0 => String::new(),
            1 => "1 jeu".into(),
            n => format!("{n} jeux"),
        };
        self.ui.text_right(cv, w - 2 * g, 2 * g, u * 4 / 5, DIM, &count);

        let (top, row) = (5 * g, g * 2);
        let bottom = h - 3 * g;
        let shown = ((bottom - top) / row).max(1) as usize;
        let total = self.games.len() + 1;
        let first = self.sel.saturating_sub(shown / 2).min(total.saturating_sub(shown));
        if self.games.is_empty() {
            let text = "Aucun jeu pour l'instant. Choisis le dossier de tes jeux NES, ou glisse un jeu sur cette fenêtre.";
            for (i, l) in self.ui.wrap(text, u, w - 4 * g).iter().enumerate() {
                self.ui.text(cv, 2 * g, top + 3 * g + i as i32 * g * 3 / 2, u, DIM, l);
            }
        }
        for (line, i) in (first..total.min(first + shown)).enumerate() {
            let y = top + line as i32 * row;
            let on = i == self.sel;
            if on {
                fill(cv, g, y, w - 2 * g, row, BAR);
                fill(cv, g, y, g / 4, row, ACCENT);
            }
            let ty = y + g * 2 / 5;
            let ink = if on { INK } else { Color::RGB(0xBC, 0xBE, 0xC6) };
            match self.games.get(i) {
                Some(e) => {
                    let (name, folder) = (e.name.clone(), e.folder.clone());
                    let folder = self.ui.fit(&folder, u * 3 / 4, w / 4);
                    let fw = self.ui.width(&folder, u * 3 / 4);
                    self.ui.text_right(cv, w - 2 * g, ty + g / 8, u * 3 / 4, DIM, &folder);
                    let name = self.ui.fit(&name, u, w - 5 * g - fw);
                    self.ui.text(cv, 2 * g, ty, u, ink, &name);
                }
                None => self.ui.text(cv, 2 * g, ty, u, if on { INK } else { DIM }, "Choisir un autre dossier de jeux…"),
            }
        }
        if total > shown {
            let track = shown as i32 * row;
            let bar = (track * shown as i32 / total as i32).max(g);
            let at = (track - bar) * first as i32 / (total - shown) as i32;
            fill(cv, w - g * 2 / 3, top + at, g / 4, bar, DIM);
        }
        self.ui.text(
            cv,
            2 * g,
            h - 2 * g,
            u * 3 / 4,
            DIM,
            "A ou Entrée : jouer    ·    Select + Start ou Échap : menu du jeu    ·    F11 : plein écran",
        );
    }

    fn draw_menu(&mut self, cv: &mut Canvas<Window>, w: i32, h: i32, u: u32) {
        cv.set_blend_mode(sdl2::render::BlendMode::Blend);
        fill(cv, 0, 0, w, h, Color::RGBA(0, 0, 0, 150));
        cv.set_blend_mode(sdl2::render::BlendMode::None);
        let g = u as i32;
        let items = self.items();
        let full = cv.window().fullscreen_state() != FullscreenType::Off;
        let Some(s) = &self.session else { return };
        let pw = (g * 30).min(w - 2 * g);
        let ph = (items.len() as i32 * 2 + 7) * g;
        let (x, y) = ((w - pw) / 2, ((h - ph) / 2).max(0));
        fill(cv, x, y, pw, ph, BACK);
        let title = self.ui.fit(&s.title, u, pw - 2 * g);
        self.ui.text(cv, x + g, y + g, u, INK, &title);
        let hz = |r: Region| if r == Region::Ntsc { "60 Hz" } else { "50 Hz" };
        let info = format!("{}, d'après : {}. Circuit n° {}.", hz(s.auto_region), s.region_source, s.mapper);
        self.ui.text(cv, x + g, y + g * 5 / 2, u * 7 / 10, DIM, &info);
        let at = self.menu_sel.min(items.len() - 1);
        for (i, item) in items.iter().enumerate() {
            let ry = y + g * 9 / 2 + i as i32 * 2 * g;
            if i == at {
                fill(cv, x, ry, pw, 2 * g, BAR);
                fill(cv, x, ry, g / 4, 2 * g, ACCENT);
            }
            let on_off = |b: bool| if b { "oui" } else { "non" }.to_string();
            let (label, value) = match item {
                Item::Resume => ("Reprendre", String::new()),
                Item::Save(n) => ("Enregistrer la partie", format!("‹ {} › {}", n + 1, s.slot_label(*n))),
                Item::Load(n) => ("Charger la partie", format!("‹ {} › {}", n + 1, s.slot_label(*n))),
                Item::Region => (
                    "Vitesse",
                    match library::region_choice(&self.cfg, s.id) {
                        None => format!("‹ automatique, {} ›", hz(s.auto_region)),
                        Some(Region::Ntsc) => "‹ 60 Hz (US et Japon) ›".into(),
                        Some(_) => "‹ 50 Hz (Europe) ›".into(),
                    },
                ),
                Item::Disk => {
                    let side = s.nes.cart.mapper.disk_side();
                    let name = side.map_or("éjectée".into(), |n| format!("{}, face {}", n / 2 + 1, if n % 2 == 0 { 'A' } else { 'B' }));
                    ("Disquette", format!("‹ {name} ›"))
                }
                Item::Fullscreen => ("Plein écran", on_off(full)),
                Item::Volume => ("Volume", format!("‹ {} % ›", self.volume)),
                Item::Stats => ("Afficher les mesures", on_off(self.stats)),
                Item::Pad => ("Régler la manette", String::new()),
                Item::Reset => ("Redémarrer le jeu", String::new()),
                Item::Quit => ("Retour à la liste des jeux", String::new()),
            };
            self.ui.text(cv, x + g, ry + g * 2 / 5, u, INK, label);
            self.ui.text_right(cv, x + pw - g, ry + g * 2 / 5, u, DIM, &value);
        }
    }

    fn draw_setup(&mut self, cv: &mut Canvas<Window>, w: i32, h: i32, u: u32) {
        let Screen::PadSetup { pad, map, .. } = &self.screen else { return };
        let name = self.input.pads.get(*pad).map(|p| p.name()).unwrap_or_default();
        let g = u as i32;
        let done = map.len().min(SETUP.len() - 1);
        self.ui.text_center(cv, w / 2, h / 2 - 7 * g, u, DIM, &format!("Réglage de la manette : {name}"));
        self.ui.text_center(cv, w / 2, h / 2 - 4 * g, u, INK, "Appuie sur");
        self.ui.text_center(cv, w / 2, h / 2 - 2 * g, u * 3, INK, SETUP[done].0);
        let step = format!("{} sur {}", done + 1, SETUP.len());
        self.ui.text_center(cv, w / 2, h / 2 + 3 * g, u * 4 / 5, DIM, &step);
        self.ui.text_center(cv, w / 2, h - 3 * g, u * 4 / 5, DIM, "Échap : annuler et garder les boutons actuels");
    }

    /// De quoi savoir d'où vient un ralentissement : du jeu, du PC ou de l'écran.
    fn draw_stats(&mut self, cv: &mut Canvas<Window>, u: u32) {
        let Some(s) = &self.session else { return };
        let screen = match self.pacer.locked() {
            Some(1) => "calé sur l'écran".to_string(),
            Some(k) => format!("1 image tous les {k} battements"),
            None => "indépendant de l'écran".to_string(),
        };
        let lines = [
            format!("Jeu : {:.1} images/s (console : {:.2})", self.fps_count.2, s.nes.region.fps()),
            format!("Écran : {:.2} Hz, {screen}", self.pacer.refresh()),
            format!("Son : {:.0} ms d'avance", self.audio_level / RATE as f64 * 1000.0),
            format!("Ralentissements du jeu lui-même : {}", s.nes.lag_frames),
            format!("Retards du PC : {}", self.pacer.late),
        ];
        let size = u * 7 / 10;
        let (g, step) = (u as i32, size as i32 * 3 / 2);
        let wide = lines.iter().map(|l| self.ui.width(l, size)).max().unwrap_or(0);
        fill(cv, 0, 0, wide + g, step * lines.len() as i32 + g / 2, BACK);
        for (i, l) in lines.iter().enumerate() {
            self.ui.text(cv, g / 2, g / 4 + i as i32 * step, size, INK, l);
        }
    }
}

/// Pistolet : la souris vise, le clic gauche tire.
fn gun(cv: &Canvas<Window>, (x, y, trigger): (i32, i32, bool)) -> Gun {
    let (Ok((w, h)), (lw, lh)) = (cv.output_size(), cv.window().size()) else { return Gun::default() };
    // La souris est donnée en points de fenêtre, l'image en pixels.
    let (x, y) = (x * w as i32 / lw.max(1) as i32, y * h as i32 / lh.max(1) as i32);
    let r = picture(w as i32, h as i32);
    let inside = r.contains_point((x, y));
    let pos = inside.then(|| {
        let px = (x - r.x()) * WIDTH as i32 / r.width() as i32;
        let py = (y - r.y()) * HEIGHT as i32 / r.height() as i32;
        (px as u16, py as u16)
    });
    Gun { pos, trigger }
}
