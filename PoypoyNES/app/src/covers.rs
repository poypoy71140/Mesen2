//! Jaquettes : recherche sur le PC, décodage en arrière-plan, et téléchargement de
//! celles qui manquent.
//!
//! Même méthode que Mesen Poypoy : le jeu est reconnu dans les listes No-Intro du
//! projet libretro par son empreinte, sinon par son titre, puis l'image vient de
//! libretro-thumbnails. Les images déjà rangées dans Mesen servent en priorité.

use crate::config;
use crate::game::Console;
use crate::gfx::{Gfx, Picture};
use crate::journal::log;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

const KINDS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

/// Dossier des jaquettes d'une console, pour que deux jeux du même nom gardent chacun la leur.
pub fn folder(own: &Path, console: Console) -> PathBuf {
    if console == Console::Nes { own.to_path_buf() } else { own.join(console.name()) }
}
/// Image du même nom que le jeu : celles du joueur passent avant les téléchargées.
pub fn find(own: &Path, console: Console, name: &str, game: &Path) -> Option<PathBuf> {
    let own = folder(own, console);
    // Mesen ne range pas ses jaquettes par console.
    let mesen = config::mesen_dir().filter(|_| console == Console::Nes).map(|d| d.join("Covers"));
    let folder = game.parent().map(Path::to_path_buf);
    let dirs = [
        Some(own.clone()),
        mesen.clone(),
        folder.as_ref().map(|f| f.join("Covers")),
        folder,
        Some(own.join("Auto")),
        mesen.map(|m| m.join("Auto")),
    ];
    dirs.into_iter().flatten().find_map(|d| KINDS.iter().map(|k| d.join(format!("{name}.{k}"))).find(|p| p.is_file()))
}
pub fn is_image(p: &Path) -> bool {
    p.extension().is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

// --- Images à l'écran ---

struct Decoded {
    path: PathBuf,
    big: Option<image::RgbaImage>,
    small: Option<image::RgbaImage>,
}
enum Slot {
    Waiting,
    Ready(Picture),
    Broken,
}

/// Garde les images récentes ; le décodage se fait à part pour que le défilement reste fluide.
pub struct Cache {
    ask: Sender<PathBuf>,
    done: Receiver<Decoded>,
    slots: HashMap<PathBuf, (Slot, u64)>,
    tick: u64,
}

impl Cache {
    const MAX: usize = 90;

    pub fn new() -> Self {
        let (ask, jobs) = channel::<PathBuf>();
        let (send, done) = channel();
        std::thread::spawn(move || {
            for path in jobs {
                let big = decode(&path).map_err(|e| log(format!("Image illisible : {} ({e})", file_name(&path)))).ok();
                let small = big.as_ref().map(|i| {
                    let h = 72;
                    image::imageops::thumbnail(i, (i.width() * h / i.height().max(1)).max(1), h)
                });
                if send.send(Decoded { path, big, small }).is_err() {
                    return;
                }
            }
        });
        Cache { ask, done, slots: HashMap::new(), tick: 0 }
    }
    /// À appeler une fois par affichage.
    pub fn poll(&mut self, g: &Gfx) {
        self.tick += 1;
        while let Ok(d) = self.done.try_recv() {
            let pic = d.big.and_then(|b| {
                Some(Picture {
                    tex: g.texture(b.width(), b.height(), &b, true)?,
                    small: d.small.and_then(|s| g.texture(s.width(), s.height(), &s, true)),
                    w: b.width() as f32,
                    h: b.height() as f32,
                })
            });
            self.slots.insert(d.path, (pic.map_or(Slot::Broken, Slot::Ready), self.tick));
        }
        if self.slots.len() > Self::MAX {
            let old = self.slots.iter().filter(|s| s.1 .1 + 2 < self.tick && !matches!(s.1 .0, Slot::Waiting));
            if let Some(p) = old.min_by_key(|s| s.1 .1).map(|s| s.0.clone()) {
                self.forget(&p);
            }
        }
    }
    pub fn get(&mut self, path: &Path) -> Option<&Picture> {
        if !self.slots.contains_key(path) {
            let _ = self.ask.send(path.to_path_buf());
            self.slots.insert(path.to_path_buf(), (Slot::Waiting, self.tick));
        }
        let s = self.slots.get_mut(path)?;
        s.1 = self.tick;
        if let Slot::Ready(p) = &s.0 { Some(p) } else { None }
    }
    /// Le fichier a changé : il sera relu.
    pub fn forget(&mut self, path: &Path) {
        if let Some((Slot::Ready(p), _)) = self.slots.remove(path) {
            p.free();
        }
    }
    pub fn lost(&mut self) {
        self.slots.clear();
    }
}

fn decode(path: &Path) -> Result<image::RgbaImage, String> {
    let i = image::load_from_memory(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(if i.width() > 440 { i.thumbnail(440, 1200) } else { i }.to_rgba8())
}
fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

// --- Téléchargement ---

pub struct Wanted {
    pub name: String,
    pub path: PathBuf,
    /// Empreintes du fichier entier et du contenu sans en-tête.
    pub crc: [u32; 2],
    pub console: Console,
    /// Jeu sur disquette, rangé dans la deuxième liste de la NES.
    pub disk: bool,
}

pub enum Progress {
    /// Fait, total, et l'image obtenue pour ce jeu.
    Game(usize, usize, PathBuf, Option<PathBuf>),
    End,
}

pub struct Downloader {
    pub news: Receiver<Progress>,
    stop: Arc<AtomicBool>,
}
impl Drop for Downloader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

const LISTS: &str = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/";
const IMAGES: &str = "https://raw.githubusercontent.com/libretro-thumbnails/";
#[cfg(test)]
const NES: &str = "Nintendo - Nintendo Entertainment System";
const FDS: &str = "Nintendo - Family Computer Disk System";

impl Downloader {
    /// `pause` est vrai pendant une partie : rien n'est téléchargé pour ne pas gêner le jeu.
    pub fn start(own: PathBuf, games: Vec<Wanted>, pause: Arc<AtomicBool>) -> Self {
        let (send, news) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        std::thread::spawn(move || {
            let result = run(&own, &games, &send, &|| {
                while pause.load(Ordering::Relaxed) && !halt.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                halt.load(Ordering::Relaxed)
            });
            if let Err(e) = result {
                log(format!("Téléchargement des jaquettes arrêté : {e}"));
            }
            let _ = send.send(Progress::End);
        });
        Downloader { news, stop }
    }
}

struct Known {
    system: &'static str,
    name: String,
    full: String,
    main: String,
    crc: HashSet<u32>,
}

fn run(own: &Path, games: &[Wanted], send: &Sender<Progress>, stopped: &dyn Fn() -> bool) -> Result<(), String> {
    let auto = |g: &Wanted| folder(own, g.console).join("Auto");
    let missing: Vec<&Wanted> = games.iter().filter(|g| !recently_missing(&auto(g), g.console, &g.name)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    let net = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).user_agent("ConsolesPoypoy").build();
    // Listes déjà lues, une fois par console.
    let mut lists: Vec<(Console, Vec<Known>)> = Vec::new();
    log(format!("Jaquettes à chercher : {}", missing.len()));
    let mut found = 0;
    for (i, g) in missing.iter().enumerate() {
        if stopped() {
            return Ok(());
        }
        if !lists.iter().any(|l| l.0 == g.console) {
            let mut known = Vec::new();
            for system in g.console.lists() {
                known.extend(list(&net, &own.join("Auto"), system)?);
            }
            lists.push((g.console, known));
        }
        let known = lists.iter().find(|l| l.0 == g.console).map_or(&[][..], |l| &l.1);
        let file = download(&net, &auto(g), g, known)?;
        found += file.is_some() as usize;
        if send.send(Progress::Game(i + 1, missing.len(), g.path.clone(), file)).is_err() {
            return Ok(());
        }
    }
    log(format!("Jaquettes trouvées : {found} sur {}", missing.len()));
    Ok(())
}

/// Déjà cherchée sans succès depuis moins de deux semaines, ici ou dans Mesen.
fn recently_missing(auto: &Path, console: Console, name: &str) -> bool {
    let mesen = config::mesen_dir().filter(|_| console == Console::Nes).map(|d| d.join("Covers/Auto"));
    [Some(auto.to_path_buf()), mesen].into_iter().flatten().any(|d| {
        let age = fs::metadata(d.join(format!("{name}.notfound"))).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        age.is_some_and(|a| a < Duration::from_secs(14 * 86_400))
    })
}

fn get(net: &ureq::Agent, url: &str) -> Result<Option<Vec<u8>>, String> {
    match net.get(url).call() {
        Ok(r) => {
            let mut data = Vec::new();
            r.into_reader().take(20 << 20).read_to_end(&mut data).map_err(|e| e.to_string())?;
            Ok(Some(data))
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
/// Écrit un nom dans une adresse web.
fn escape(s: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    s.bytes().map(|b| if safe(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn list(net: &ureq::Agent, auto: &Path, system: &'static str) -> Result<Vec<Known>, String> {
    let ours = auto.join("Listes").join(format!("{system}.dat"));
    let mesen = config::mesen_dir().map(|d| d.join("Covers/Auto/Database").join(format!("{system}.dat")));
    let text = match mesen.iter().chain([&ours]).find_map(|p| fs::read(p).ok()) {
        Some(t) => t,
        None => {
            let data = get(net, &format!("{LISTS}{}/{}.dat", if system.contains("CD") { "redump" } else { "no-intro" }, escape(system)))?.ok_or("liste des jeux introuvable")?;
            config::write_safely(&ours, &data).map_err(|e| e.to_string())?;
            data
        }
    };
    Ok(parse(system, &String::from_utf8_lossy(&text)))
}
fn parse(system: &'static str, text: &str) -> Vec<Known> {
    let mut out: Vec<Known> = Vec::new();
    let mut fresh = false;
    for line in text.lines().map(str::trim) {
        if line == "game (" {
            fresh = true;
        } else if let Some(name) = line.strip_prefix("name \"").and_then(|l| l.strip_suffix('"')) {
            if std::mem::take(&mut fresh) && out.last().is_none_or(|k| k.name != name) {
                let main = name.split(" - ").next().unwrap_or(name);
                out.push(Known { system, name: name.into(), full: normalize(name), main: normalize(main), crc: HashSet::new() });
            }
        } else if line.starts_with("rom (") {
            let crc = line.split(" crc ").nth(1).and_then(|r| u32::from_str_radix(r.get(..8)?, 16).ok());
            if let (Some(k), Some(c)) = (out.last_mut(), crc) {
                k.crc.insert(c);
            }
        }
    }
    out
}

fn candidates<'a>(g: &Wanted, known: &'a [Known]) -> Vec<&'a Known> {
    let same = known.iter().find(|k| g.crc.iter().any(|c| k.crc.contains(c)));
    let title = normalize(same.map_or(&g.name, |k| &k.name));
    let region = region(&g.name);
    let mut all: Vec<(&Known, i32)> = known
        .iter()
        .filter_map(|k| {
            let score = if same.is_some_and(|s| std::ptr::eq(s, k)) {
                2.0
            } else {
                similarity(&title, &k.full).max(similarity(&title, &k.main) * 0.98)
            };
            (score >= 0.6).then_some((k, (score * 1000.0).round() as i32))
        })
        .collect();
    all.sort_by_key(|(k, score)| {
        let far = region.is_some_and(|r| !k.name.contains(r));
        let place = ["France", "Europe", "World", "USA"].iter().position(|p| k.name.contains(p)).unwrap_or(9);
        let wrong_system = g.disk != (k.system == FDS);
        (-score, far, wrong_system, k.name.matches('(').count(), place)
    });
    all.into_iter().map(|a| a.0).take(6).collect()
}

fn download(net: &ureq::Agent, auto: &Path, g: &Wanted, known: &[Known]) -> Result<Option<PathBuf>, String> {
    for k in candidates(g, known) {
        let mut name: String = k.name.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect();
        name += ".png";
        for _ in 0..2 {
            let url = format!("{IMAGES}{}/master/Named_Boxarts/{}", k.system.replace(' ', "_"), escape(&name));
            let Some(data) = get(net, &url)? else { break };
            if data.len() <= 300 {
                // Un petit fichier est un renvoi vers une autre image.
                let link = String::from_utf8_lossy(&data).trim().to_string();
                name = link.rsplit('/').next().unwrap_or_default().to_string();
                continue;
            }
            if image::load_from_memory(&data).is_ok() {
                let file = auto.join(format!("{}.png", g.name));
                config::write_safely(&file, &data).map_err(|e| e.to_string())?;
                return Ok(Some(file));
            }
            break;
        }
    }
    let _ = config::write_safely(&auto.join(format!("{}.notfound", g.name)), b"");
    Ok(None)
}

fn region(name: &str) -> Option<&'static str> {
    let tag = |t: &str| name.contains(&format!("({t})")) || name.contains(&format!("({t},"));
    let all = [("USA", "U"), ("Europe", "E"), ("Japan", "J"), ("France", "F"), ("Germany", "G"), ("Spain", "S"), ("Italy", "I")];
    all.into_iter().find(|(long, short)| tag(long) || tag(short)).map(|r| r.0)
}

fn plain(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' | 'õ' | 'ō' => 'o',
        'ù' | 'û' | 'ü' | 'ú' | 'ū' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    }
}
/// Mots utiles d'un titre : sans étiquettes, accents, ponctuation ni articles.
fn normalize(name: &str) -> String {
    let mut text = String::new();
    let (mut depth, mut before) = (0, ' ');
    for c in name.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                text.push(' ');
            }
            ')' | ']' => depth -= 1,
            _ if depth > 0 => {}
            '\'' => {}
            c => {
                if before.is_lowercase() && c.is_uppercase() {
                    text.push(' '); // SuperMario
                }
                text.extend(c.to_lowercase().map(plain).map(|c| if c.is_alphanumeric() { c } else { ' ' }));
            }
        }
        before = c;
    }
    let skip = ["the", "a", "an", "of", "and", "1", "i", "fr", "fra", "french", "francais", "vf", "trad", "usa", "eur", "jap"];
    let words = text.split_whitespace().filter(|w| !skip.contains(w)).map(|w| match w {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "v" => "5",
        "vi" => "6",
        "brothers" => "bros",
        w => w,
    });
    words.collect::<Vec<_>>().join(" ")
}
/// 0 = rien à voir, 1 = même titre.
fn similarity(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b || a.replace(' ', "") == b.replace(' ', "") {
        return 1.0;
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    // Une suite est un autre jeu.
    let numbers = |w: &[&str]| -> HashSet<String> {
        w.iter().filter(|w| w.starts_with(|c: char| c.is_ascii_digit())).map(|w| w.to_string()).collect()
    };
    if numbers(&a) != numbers(&b) {
        return 0.0;
    }
    let common = a.iter().collect::<HashSet<_>>().iter().filter(|w| b.contains(w)).count();
    2.0 * common as f32 / (a.len() + b.len()) as f32 * 0.95
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"
game (
	name "Super Mario Bros. (World)"
	rom ( name "Super Mario Bros. (World).nes" size 40976 crc 3337EC46 md5 0 )
)
game (
	name "Super Mario Bros. 3 (USA)"
	rom ( name "x" size 1 crc 00000003 md5 0 )
)
game (
	name "Super Mario Bros. 3 (Europe)"
	rom ( name "x" size 1 crc 00000004 md5 0 )
)
game (
	name "Legend of Zelda, The (Europe)"
	rom ( name "x" size 1 crc 00000005 md5 0 )
)"#;

    #[test]
    fn jeu_reconnu() {
        let known = parse(NES, LIST);
        assert_eq!(known.len(), 4);
        let first = |name: &str, crc: u32| {
            let w = Wanted { name: name.into(), path: PathBuf::new(), crc: [crc, 0], console: Console::Nes, disk: false };
            candidates(&w, &known).first().map(|k| k.name.clone())
        };
        assert_eq!(first("mon jeu", 0x3337EC46).as_deref(), Some("Super Mario Bros. (World)"));
        assert_eq!(first("Super Mario Bros 3 (E)", 9).as_deref(), Some("Super Mario Bros. 3 (Europe)"));
        assert_eq!(first("SuperMario Bros. III (USA)", 9).as_deref(), Some("Super Mario Bros. 3 (USA)"));
        assert_eq!(first("Legend of Zelda, The (FR) (1.0)", 9).as_deref(), Some("Legend of Zelda, The (Europe)"));
        assert_eq!(first("Contra", 9), None);
    }
}
