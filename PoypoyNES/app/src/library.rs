//! Liste des jeux du dossier, chargement et sauvegardes.

use crate::config::{self, Config};
use crate::game::{Console, Game};
use crate::lang::t;
use consoles::{Firmware, Machine, Media, System};
use nes_core::nes::Nes;
use nes_core::patch::{self, Problem};
use nes_core::rom::{self, Extras};
use nes_core::Region;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const SLOTS: usize = 4;

/// Dernière partie, puis les emplacements 1 à 4.
pub const STATES: usize = SLOTS + 1;

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    /// Nom sans les étiquettes : « Some Game, The (USA) » devient « The Some Game ».
    pub title: String,
    /// Sous-dossier, pour distinguer deux jeux du même nom.
    pub folder: String,
    pub path: PathBuf,
    pub console: Console,
    pub cover: Option<PathBuf>,
    pub saves: Option<Saves>,
}

/// Ce qui demande d'ouvrir le fichier du jeu : lu après coup, en arrière-plan.
#[derive(Clone)]
pub struct Saves {
    pub base: PathBuf,
    pub crc: [u32; 2],
    /// Un correctif posé à côté du jeu est appliqué.
    pub patched: bool,
    pub states: [bool; STATES],
    /// Dernière fois que le jeu a été quitté.
    pub played: Option<SystemTime>,
}

impl Saves {
    pub fn read(game: &Path, saves: &Path) -> Option<Saves> {
        let (base, crc, patched) = match quick(game) {
            Some(crc) => (base(saves, &stem(game), crc), [crc; 2], false),
            None => {
                let g = Opened::read(game).ok()?;
                (g.base(saves), g.crc, g.patch.is_some())
            }
        };
        let mut s = Saves { base, crc, patched, states: [false; STATES], played: None };
        s.refresh();
        Some(s)
    }
    pub fn state(&self, slot: usize) -> PathBuf {
        state_path(&self.base, slot)
    }
    pub fn picture(&self, slot: usize) -> PathBuf {
        with_suffix(&self.base, &format!("etat{slot}.png"))
    }
    pub fn refresh(&mut self) {
        self.states = std::array::from_fn(|i| self.state(i).is_file());
        self.played = fs::metadata(self.state(0)).and_then(|m| m.modified()).ok();
    }
    /// Range la dernière partie dans un emplacement.
    pub fn store(&mut self, slot: usize) -> std::io::Result<()> {
        config::write_safely(&self.state(slot), &fs::read(self.state(0))?)?;
        if let Ok(p) = fs::read(self.picture(0)) {
            config::write_safely(&self.picture(slot), &p)?;
        }
        self.states[slot] = true;
        Ok(())
    }
}
fn state_path(base: &Path, slot: usize) -> PathBuf {
    with_suffix(base, &format!("etat{slot}"))
}

/// Cherche les jeux en arrière-plan : la liste d'abord, puis le détail de chacun.
pub enum Found {
    List(Vec<Entry>),
    Saves(PathBuf, Saves),
    End,
}
pub fn load(roots: Vec<PathBuf>, saves: PathBuf, covers: PathBuf) -> std::sync::mpsc::Receiver<Found> {
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut list = scan(&roots);
        for e in &mut list {
            e.cover = crate::covers::find(&covers, e.console, &e.name, &e.path);
        }
        let paths: Vec<PathBuf> = list.iter().map(|e| e.path.clone()).collect();
        if send.send(Found::List(list)).is_err() {
            return;
        }
        for p in paths {
            if let Some(s) = Saves::read(&p, &saves) {
                if send.send(Found::Saves(p, s)).is_err() {
                    return;
                }
            }
        }
        let _ = send.send(Found::End);
    });
    recv
}

fn clean_title(name: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            '_' if depth == 0 => out.push(' '),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for a in ["The", "A", "An", "Les", "Le", "La"] {
        if let Some((head, tail)) = out.split_once(&format!(", {a}")) {
            if tail.is_empty() || tail.starts_with(' ') {
                out = format!("{a} {head}{tail}");
                break;
            }
        }
    }
    if out.is_empty() { name.to_string() } else { out }
}

/// Fichier de constructeur, à ne pas prendre pour un jeu.
fn is_firmware(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("bios") || ["[bios]", "_bios", "syscard", "system card", "bootrom"].iter().any(|w| n.contains(w))
}
/// Console d'un jeu dont on ne connaît que le nom, faute de pouvoir lire le début du fichier.
fn guess(name: &str, size: u64) -> Option<System> {
    let bare = ["md", "bin"].iter().any(|x| Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(x)));
    if bare { (0x1_0000..0x80_0000).contains(&size).then_some(System::MegaDrive) } else { System::of(name, &[], size) }
}
fn in_archive(name: &str) -> bool {
    !is_firmware(name) && (rom::is_game(name) || System::maybe(name))
}
/// Reconnaît la console d'un fichier ; rien si ce n'est pas un jeu.
fn recognize(path: &Path) -> Option<Console> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if is_firmware(&name) {
        return None;
    }
    if rom::is_game(&name) {
        return Some(Console::Nes);
    }
    if System::is_disc(&name) {
        return System::of_disc(path).map(Console::Other);
    }
    if rom::is_archive(&name) {
        let file = std::io::BufReader::new(fs::File::open(path).ok()?);
        let inside = rom::peek(&name, file, &in_archive, consoles::HEAD);
        return inside.iter().find_map(|f| match rom::is_game(&f.name) {
            true => Some(Console::Nes),
            false if f.head.is_empty() => guess(&f.name, f.size).map(Console::Other),
            false => System::of(&f.name, &f.head, f.size).map(Console::Other),
        });
    }
    if !System::maybe(&name) {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut head = Vec::new();
    file.take(consoles::HEAD as u64).read_to_end(&mut head).ok()?;
    System::of(&name, &head, len).map(Console::Other)
}

/// Cherche les jeux dans des dossiers et leurs sous-dossiers.
pub fn scan(roots: &[PathBuf]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        scan_one(root, &mut seen, &mut out);
    }
    out.sort_by_cached_key(|e: &Entry| (e.name.to_lowercase(), e.folder.to_lowercase()));
    out
}
fn scan_one(root: &Path, seen: &mut HashSet<PathBuf>, out: &mut Vec<Entry>) {
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        // Un dossier déjà vu par un autre chemin de la liste.
        if !seen.insert(dir.clone()) {
            continue;
        }
        let Ok(list) = fs::read_dir(&dir) else { continue };
        for e in list.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                if depth < 5 && !name.starts_with('.') && !name.eq_ignore_ascii_case("bios") {
                    todo.push((path, depth + 1));
                }
                continue;
            }
            if out.len() >= 20_000 {
                return;
            }
            if let Some(console) = recognize(&path) {
                let folder = dir.strip_prefix(root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let name = stem(&path);
                out.push(Entry { title: clean_title(&name), name, folder, path, console, cover: None, saves: None });
            }
        }
    }
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Dossiers où chercher les fichiers de constructeurs : le nôtre, celui de Mesen, et près des jeux.
fn bios_dirs(cfg: &Config, game: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![cfg.dir().join("BIOS"), cfg.dir().to_path_buf(), cfg.dir().join("Firmware")];
    dirs.extend(config::mesen_dir().map(|d| d.join("Firmware")));
    // Le dossier du jeu, puis jusqu'à deux niveaux au-dessus.
    dirs.extend(game.ancestors().skip(1).take(3).flat_map(|d| [d.to_path_buf(), d.join("BIOS")]));
    dirs
}
/// Fichier de constructeur, reconnu à son nom et à sa taille.
fn find_firmware(dirs: &[PathBuf], f: Firmware) -> Option<Vec<u8>> {
    let files: Vec<PathBuf> = dirs.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).collect();
    f.names().iter().find_map(|n| {
        let same = |p: &&PathBuf| p.file_name().is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(n));
        files.iter().filter(same).find_map(|p| {
            let data = fs::read(p).ok()?;
            if f.right_size(data.len()) {
                crate::journal::log(format!("Fichier de constructeur : {n}"));
                return Some(data);
            }
            crate::journal::log(format!("{n} ignoré : {} octets, ce n'est pas la bonne taille", data.len()));
            None
        })
    })
}
/// BIOS du lecteur de disquettes : le nôtre, celui de Mesen, ou une archive du dossier des jeux.
fn find_disk_bios(cfg: &Config, game: &Path) -> Option<Vec<u8>> {
    let dirs = bios_dirs(cfg, game);
    for d in &dirs {
        if let Ok(b) = fs::read(d.join("disksys.rom")) {
            if b.len() == 8192 {
                return Some(b);
            }
        }
    }
    for d in &dirs {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let small = e.metadata().is_ok_and(|m| m.is_file() && m.len() < 1 << 20);
            if !small || !(name.contains("bios") || name.contains("disk system") || name.contains("disksys")) {
                continue;
            }
            let Ok(data) = fs::read(e.path()) else { continue };
            if rom::is_disk_bios(&data) {
                return Some(data);
            }
            if let Some(b) = name.ends_with(".zip").then(|| rom::zip_disk_bios(data)).flatten() {
                return Some(b);
            }
        }
    }
    None
}

/// Une partie en cours.
pub struct Session {
    pub game: Game,
    pub console: Console,
    pub title: String,
    pub id: u32,
    /// Circuit d'une cartouche de NES.
    pub mapper: u16,
    pub auto_region: Region,
    pub region_source: &'static str,
    pub notice: Option<String>,
    /// Correctif appliqué.
    pub patch: Option<String>,
    /// Correctif refusé.
    pub warning: Option<String>,
    base: PathBuf,
    /// Pays d'après le nom du fichier.
    named: Option<consoles::Region>,
    /// Dernier contenu écrit de chaque mémoire à pile, par extension.
    saved: consoles::Saves,
}

pub fn region_choice(cfg: &Config, id: u32) -> Option<Region> {
    match cfg.get(&format!("region.{id:08X}"))? {
        "60" => Some(Region::Ntsc),
        "50" => Some(Region::Pal),
        "dendy" => Some(Region::Dendy),
        _ => None,
    }
}

/// Mémoires à pile des consoles : cartouche, horloge, mémoire interne et cartouche mémoire du Mega-CD.
const BATTERY: [&str; 4] = ["sav", "rtc", "bram", "ramc"];

/// Pays de la console à allumer : le choix du joueur, sinon le nom du fichier.
fn other_region(cfg: &Config, id: u32, named: Option<consoles::Region>) -> Option<consoles::Region> {
    use consoles::Region::{Europe, Usa};
    match region_choice(cfg, id) {
        Some(Region::Ntsc) => named.filter(|r| *r != Europe).or(Some(Usa)),
        Some(_) => Some(Europe),
        None => named,
    }
}

/// Correctif du même nom que le jeu, comme pour Mesen : « Jeu.ips », ou « Jeu.nes.ips ».
fn find_patch(game: &Path) -> Option<(String, Vec<u8>)> {
    ["ips", "bps"].iter().flat_map(|x| [game.with_extension(x), with_suffix(game, x)]).find_map(|p| {
        let name = p.file_name()?.to_string_lossy().into_owned();
        Some((name, fs::read(p).ok()?))
    })
}
fn problem(p: Problem) -> &'static str {
    match p {
        Problem::Damaged => t("Patch abîmé ou illisible", "Damaged patch"),
        Problem::OtherGame => t("Patch prévu pour une autre version", "Patch made for another version"),
    }
}
pub fn is_patch(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ips") || x.eq_ignore_ascii_case("bps"))
}
/// Copie un correctif à côté du jeu, sous le bon nom. Le jeu lui-même n'est pas modifié.
pub fn install_patch(game: &Path, from: &Path) -> Result<(), String> {
    let p = fs::read(from).map_err(|e| e.to_string())?;
    let mut opened = Opened::read(game)?;
    if let Some((name, _)) = find_patch(game) {
        return Err(format!("{} : {name}", t("Ce jeu a déjà un patch", "This game already has a patch")));
    }
    let apply = if opened.console == Console::Nes { patch::apply_to_game } else { patch::apply_to_other };
    apply(&std::mem::take(&mut opened.data), &p).map_err(problem)?;
    let ext = from.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    config::write_safely(&game.with_extension(ext), &p).map_err(|e| e.to_string())
}

/// Fichier de jeu ouvert et reconnu.
struct Opened {
    title: String,
    console: Console,
    inner: String,
    /// Jeu d'origine, celui du fichier.
    data: Vec<u8>,
    /// Nom du correctif appliqué, et jeu obtenu.
    patch: Option<(String, Vec<u8>)>,
    /// Correctif présent mais laissé de côté.
    warning: Option<String>,
    id: u32,
    crc: [u32; 2],
}
impl Opened {
    fn read(path: &Path) -> Result<Opened, String> {
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let unreadable = |e| format!("impossible de lire {file} : {e}");
        if System::is_disc(&file) {
            let system = System::of_disc(path).ok_or("CD d'une console inconnue, ou fichiers manquants")?;
            // Le début suffit : la liste des pistes, ou l'empreinte du disque.
            let mut data = Vec::new();
            fs::File::open(path).and_then(|f| f.take(1 << 18).read_to_end(&mut data)).map_err(unreadable)?;
            let id = rom::fingerprint(&data);
            let (title, console) = (stem(path), Console::Other(system));
            return Ok(Opened { title, console, inner: file, data: Vec::new(), patch: None, warning: None, id, crc: [id; 2] });
        }
        let data = fs::read(path).map_err(unreadable)?;
        let known = |name: &str, d: &[u8]| {
            let nes = rom::is_game(name) || d.starts_with(b"NES\x1a") && !System::maybe(name);
            let other = || System::of(name, &d[..d.len().min(consoles::HEAD)], d.len() as u64).map(Console::Other);
            if nes { Some(Console::Nes) } else { other() }
        };
        let mut files = rom::open(&file, data, &in_archive)?.into_iter();
        let (inner, data, console) = files
            .find_map(|(n, d)| known(&n, &d).map(|c| (n, d, c)))
            .ok_or(if rom::is_archive(&file) { "aucun jeu connu dans cette archive" } else { "console inconnue" })?;
        let mut id = rom::fingerprint(&data);
        let (mut patch, mut warning) = (None, None);
        if let Some((name, p)) = find_patch(path) {
            let apply = if console == Console::Nes { patch::apply_to_game } else { patch::apply_to_other };
            match apply(&data, &p) {
                Ok(d) => {
                    id ^= rom::fingerprint(&p);
                    patch = Some((name, d));
                }
                Err(e) => warning = Some({
                    crate::journal::log(format!("Patch refusé : {name}, {e:?}"));
                    format!("{} : {}", problem(e), t("jeu lancé sans lui", "game started without it"))
                }),
            }
        }
        // Les listes de jeux ne comptent pas les octets ajoutés au début du fichier.
        let extra = if console == Console::Nes { 16 } else { data.len() % 1024 };
        let crc = [rom::fingerprint(&data), rom::fingerprint(data.get(extra..).unwrap_or_default())];
        Ok(Opened { title: stem(path), console, inner, data, patch, warning, id, crc })
    }
    fn base(&self, saves: &Path) -> PathBuf {
        base(saves, &self.title, self.id)
    }
}
fn base(saves: &Path, title: &str, id: u32) -> PathBuf {
    let safe: String = title.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    saves.join(format!("{safe} [{id:08X}]"))
}
/// Empreinte lue dans le sommaire d'un zip, sans rien décompresser : les gros jeux des autres
/// consoles prendraient trop de temps. Rien si un correctif ou un en-tête la change.
fn quick(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if !name.to_ascii_lowercase().ends_with(".zip") || find_patch(path).is_some() {
        return None;
    }
    let inside = rom::peek(&name, std::io::BufReader::new(fs::File::open(path).ok()?), &in_archive, consoles::HEAD);
    let nes = inside.iter().any(|f| rom::is_game(&f.name));
    let one = inside.iter().find(|f| System::of(&f.name, &f.head, f.size).is_some())?;
    (!nes && one.size % 1024 == 0).then_some(one.crc)
}

impl Session {
    pub fn load(cfg: &Config, path: &Path, sample_rate: f64) -> Result<Session, String> {
        let opened = Opened::read(path)?;
        if let Console::Other(system) = opened.console {
            return Session::load_other(cfg, path, opened, system);
        }
        let base = opened.base(&cfg.saves());
        let Opened { title, inner, data, patch, warning, id, .. } = opened;

        let disk = inner.to_ascii_lowercase().ends_with(".fds");
        let mut save = fs::read(with_suffix(&base, "sav")).ok();
        let mut notice = None;
        if save.is_none() {
            if let Some(d) = config::mesen_dir() {
                let ext = if disk { "ips" } else { "sav" };
                let names = [title.as_str(), inner.rsplit_once('.').map_or(&inner, |s| s.0)];
                save = names.iter().find_map(|n| fs::read(d.join("Saves").join(format!("{n}.{ext}"))).ok());
                if save.is_some() {
                    notice = Some("Sauvegarde reprise de Mesen (l'originale n'est pas modifiée)".to_string());
                }
            }
        }
        let bios = if disk { find_disk_bios(cfg, path) } else { None };
        let (patch, patched) = patch.unzip();
        let original = patched.as_ref().map(|_| &data[..]);
        let game = rom::load(&inner, patched.as_deref().unwrap_or(&data), Extras { original, save, disk_bios: bios.as_deref() })?;
        let (auto_region, region_source, mapper) = (game.region, game.region_source, game.mapper_id);
        let region = region_choice(cfg, id).unwrap_or(auto_region);
        let nes = Nes::new(game, region, sample_rate);
        if nes.save_data().is_none() {
            notice = None;
        }
        // Une sauvegarde reprise de Mesen est recopiée chez nous dès la première écriture.
        let saved = nes.save_data().filter(|_| notice.is_none()).map(|d| ("sav".to_string(), d)).into_iter().collect();
        let game = Game::Nes(Box::new(nes));
        let console = Console::Nes;
        Ok(Session { game, console, title, id, mapper, auto_region, region_source, notice, patch, warning, base, named: None, saved })
    }

    fn load_other(cfg: &Config, path: &Path, opened: Opened, system: System) -> Result<Session, String> {
        let base = opened.base(&cfg.saves());
        let Opened { title, console, inner, data, patch, warning, id, .. } = opened;
        let (patch, patched) = patch.unzip();
        let named = if console.two_speeds() || matches!(system, System::PcEngine) {
            [title.as_str(), &inner].iter().find_map(|n| consoles::from_name(n))
        } else {
            None
        };
        let saved: consoles::Saves = BATTERY
            .iter()
            .filter_map(|x| Some((x.to_string(), fs::read(with_suffix(&base, x)).ok()?)))
            .collect();
        let dirs = bios_dirs(cfg, path);
        let media = Media {
            system,
            rom: patched.unwrap_or(data),
            disc: System::is_disc(&inner).then(|| path.to_path_buf()),
            firmware: Box::new(move |f| find_firmware(&dirs, f)),
        };
        let chosen = other_region(cfg, id, named);
        let machine = Machine::new(media, chosen, saved.clone())?;
        // Sans indication dans le nom, c'est l'en-tête du jeu qui a décidé.
        let auto_region = match named {
            Some(consoles::Region::Europe) => Region::Pal,
            None if chosen.is_none() && machine.pal() => Region::Pal,
            _ => Region::Ntsc,
        };
        let region_source = if named.is_some() { "le nom du fichier" } else { "le jeu" };
        let game = Game::Other(Box::new(machine));
        Ok(Session { game, console, title, id, mapper: 0, auto_region, region_source, notice: None, patch, warning, base, named, saved })
    }

    /// Éteint et rallume la console.
    pub fn restart(&mut self, cfg: &Config) -> Result<(), String> {
        match &mut self.game {
            Game::Nes(n) => n.reset(),
            Game::Other(m) => {
                m.restart(other_region(cfg, self.id, self.named))?;
            }
        }
        Ok(())
    }

    /// Écrit la pile de la cartouche ou la disquette si elle a changé.
    pub fn flush(&mut self) -> Result<(), String> {
        let one = match &self.game {
            Game::Nes(n) => n.save_data().map(|d| ("sav".to_string(), d)).into_iter().collect(),
            Game::Other(_) => consoles::Saves::new(),
        };
        let now = if let Game::Other(m) = &self.game { m.saves() } else { &one };
        for (ext, data) in now {
            if self.saved.get(ext) != Some(data) {
                config::write_safely(&with_suffix(&self.base, ext), data).map_err(|e| format!("sauvegarde impossible : {e}"))?;
                self.saved.insert(ext.clone(), data.clone());
            }
        }
        Ok(())
    }

    /// Emplacement 0 : la dernière partie, gardée à chaque sortie du jeu.
    pub fn save_slot(&mut self, slot: usize, image: &[u8], size: (u32, u32)) -> Result<PathBuf, String> {
        let data = self.game.save_state();
        config::write_safely(&state_path(&self.base, slot), &data).map_err(|e| format!("sauvegarde impossible : {e}"))?;
        let picture = with_suffix(&self.base, &format!("etat{slot}.png"));
        let mut png = std::io::Cursor::new(Vec::new());
        let kind = image::ColorType::Rgba8;
        if image::write_buffer_with_format(&mut png, image, size.0, size.1, kind, image::ImageFormat::Png).is_ok() {
            let _ = config::write_safely(&picture, png.get_ref());
        }
        Ok(picture)
    }
    pub fn load_slot(&mut self, slot: usize) -> Result<(), String> {
        let data = fs::read(state_path(&self.base, slot)).map_err(|_| "emplacement vide".to_string())?;
        self.game.load_state(&data)
    }
    /// « vide », « il y a 5 min »…
    pub fn slot_label(&self, slot: usize) -> String {
        let when = fs::metadata(state_path(&self.base, slot)).and_then(|m| m.modified());
        when.map_or(t("vide", "empty").into(), |t| age(SystemTime::now().duration_since(t).map_or(0, |d| d.as_secs())))
    }
}

fn age(s: u64) -> String {
    let (n, unit) = match s {
        0..=59 => return t("à l'instant", "just now").into(),
        60..=3599 => (s / 60, "min"),
        3600..=86_399 => (s / 3600, "h"),
        _ => (s / 86_400, t("j", "d")),
    };
    if crate::lang::english() { format!("{n} {unit} ago") } else { format!("il y a {n} {unit}") }
}
/// Ajoute une extension sans toucher aux points déjà présents dans le nom.
fn with_suffix(base: &Path, ext: &str) -> PathBuf {
    let mut s = base.as_os_str().to_os_string();
    s.push(".");
    s.push(ext);
    s.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_ajoute_a_cote_du_jeu() {
        let dir = std::env::temp_dir().join(format!("poypoynes-patch-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (game, file) = (dir.join("Jeu v1.0 (USA).nes"), dir.join("traduction.IPS"));
        let mut rom = b"NES\x1a\x01\0\0\0\0\0\0\0\0\0\0\0".to_vec();
        rom.resize(16 + 0x4000, 0xEA);
        fs::write(&game, &rom).unwrap();
        fs::write(&file, b"PATCH\0\0\x14\0\x02FREOF").unwrap();
        let before = Opened::read(&game).unwrap();
        install_patch(&game, &file).unwrap();
        let after = Opened::read(&game).unwrap();
        // Le fichier du jeu est intact, et la traduction a ses propres sauvegardes.
        assert_eq!(fs::read(&game).unwrap(), rom);
        assert_eq!(after.patch.as_ref().map(|p| (p.0.as_str(), &p.1[20..22])), Some(("Jeu v1.0 (USA).ips", &b"FR"[..])));
        assert_ne!(before.base(&dir), after.base(&dir));
        assert!(install_patch(&game, &file).is_err(), "un patch déjà posé n'est jamais remplacé");
        // Un patch abîmé n'empêche pas de jouer.
        fs::write(dir.join("Jeu v1.0 (USA).ips"), b"PATCH\0").unwrap();
        let broken = Opened::read(&game).unwrap();
        assert!(broken.patch.is_none() && broken.warning.is_some() && broken.id == before.id);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn jeux_de_chaque_console_reconnus() {
        let dir = std::env::temp_dir().join(format!("consoles-poypoy-liste-{}", std::process::id()));
        for d in ["Mega Drive", "BIOS"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        let mut sega = vec![0u8; 0x1_0000];
        sega[0x100..0x10F].copy_from_slice(b"SEGA MEGA DRIVE");
        fs::write(dir.join("Mega Drive/Jeu (USA).md"), &sega).unwrap();
        fs::write(dir.join("Mega Drive/LISEZMOI.md"), "# Bonjour").unwrap();
        fs::write(dir.join("BIOS/bios_CD_U.bin"), &sega).unwrap();
        fs::write(dir.join("syscard3.pce"), &sega).unwrap();
        fs::write(dir.join("Portable.gba"), &sega).unwrap();
        fs::write(dir.join("Vieux.nes"), b"NES\x1a").unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(dir.join("Dans un zip (Japan).zip")).unwrap());
        for (n, d) in [("lisezmoi.txt", &b"rien"[..]), ("Dans un zip (Japan).bin", &sega)] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, d).unwrap();
        }
        z.finish().unwrap();
        // Le même dossier donné deux fois ne compte qu'une fois.
        let list = scan(&[dir.join("Mega Drive"), dir.clone()]);
        let found: Vec<_> = list.iter().map(|e| (e.name.as_str(), e.console.key())).collect();
        assert_eq!(found, [("Dans un zip (Japan)", "md"), ("Jeu (USA)", "md"), ("Portable", "gba"), ("Vieux", "nes")]);
        // L'empreinte du sommaire et celle du contenu donnent les mêmes sauvegardes.
        let zip = &list[0].path;
        assert_eq!(quick(zip), Some(Opened::read(zip).unwrap().id));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn titres_lisibles() {
        assert_eq!(clean_title("Legend of Zelda, The (U) (PRG0) [!]"), "The Legend of Zelda");
        assert_eq!(clean_title("Zelda_no_Densetsu FR"), "Zelda no Densetsu FR");
        assert_eq!(clean_title("(essai)"), "(essai)");
    }
}
