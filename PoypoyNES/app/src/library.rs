//! Liste des jeux du dossier, chargement et sauvegardes.

use crate::config::{self, Config};
use crate::lang::t;
use nes_core::nes::Nes;
use nes_core::patch::{self, Problem};
use nes_core::rom::{self, Extras};
use nes_core::Region;
use std::fs;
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
        let g = Opened::read(game).ok()?;
        let mut s =
            Saves { base: g.base(saves), crc: g.crc, patched: g.patch.is_some(), states: [false; STATES], played: None };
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
pub fn load(root: PathBuf, saves: PathBuf, covers: PathBuf) -> std::sync::mpsc::Receiver<Found> {
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut list = scan(&root);
        for e in &mut list {
            e.cover = crate::covers::find(&covers, &e.name, &e.path);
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

/// Cherche les jeux dans un dossier et ses sous-dossiers.
pub fn scan(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        let Ok(list) = fs::read_dir(&dir) else { continue };
        for e in list.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                if depth < 5 && !name.starts_with('.') {
                    todo.push((path, depth + 1));
                }
                continue;
            }
            let zip = name.to_ascii_lowercase().ends_with(".zip");
            let keep = rom::is_game(&name)
                || (rom::is_archive(&name) && !name.contains("[BIOS]"))
                    && (!zip || fs::File::open(&path).is_ok_and(|f| rom::zip_has_game(std::io::BufReader::new(f))));
            if keep && out.len() < 20_000 {
                let folder = dir.strip_prefix(root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let name = stem(&path);
                out.push(Entry { title: clean_title(&name), name, folder, path, cover: None, saves: None });
            }
        }
    }
    out.sort_by_cached_key(|e| (e.name.to_lowercase(), e.folder.to_lowercase()));
    out
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// BIOS du lecteur de disquettes : le nôtre, celui de Mesen, ou une archive du dossier des jeux.
fn find_disk_bios(cfg: &Config, game: &Path) -> Option<Vec<u8>> {
    let mut dirs = vec![cfg.dir().to_path_buf(), cfg.dir().join("Firmware")];
    dirs.extend(config::mesen_dir().map(|d| d.join("Firmware")));
    // Le dossier du jeu, puis jusqu'à deux niveaux au-dessus.
    dirs.extend(game.ancestors().skip(1).take(3).map(Path::to_path_buf));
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
    pub nes: Nes,
    pub title: String,
    pub id: u32,
    pub mapper: u16,
    pub auto_region: Region,
    pub region_source: &'static str,
    pub notice: Option<String>,
    /// Correctif appliqué.
    pub patch: Option<String>,
    /// Correctif refusé.
    pub warning: Option<String>,
    base: PathBuf,
    saved: Option<Vec<u8>>,
}

pub fn region_choice(cfg: &Config, id: u32) -> Option<Region> {
    match cfg.get(&format!("region.{id:08X}"))? {
        "60" => Some(Region::Ntsc),
        "50" => Some(Region::Pal),
        "dendy" => Some(Region::Dendy),
        _ => None,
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
    patch::apply_to_game(&std::mem::take(&mut opened.data), &p).map_err(problem)?;
    let ext = from.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    config::write_safely(&game.with_extension(ext), &p).map_err(|e| e.to_string())
}

/// Fichier de jeu ouvert et reconnu.
struct Opened {
    title: String,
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
        let data = fs::read(path).map_err(|e| format!("impossible de lire {file} : {e}"))?;
        let (inner, data) = rom::open(&file, data)?.into_iter().next().ok_or("aucun jeu NES dans cette archive")?;
        let mut id = rom::fingerprint(&data);
        let (mut patch, mut warning) = (None, None);
        if let Some((name, p)) = find_patch(path) {
            match patch::apply_to_game(&data, &p) {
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
        let crc = [rom::fingerprint(&data), rom::fingerprint(data.get(16..).unwrap_or_default())];
        Ok(Opened { title: stem(path), inner, data, patch, warning, id, crc })
    }
    fn base(&self, saves: &Path) -> PathBuf {
        let safe: String = self.title.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        saves.join(format!("{safe} [{:08X}]", self.id))
    }
}

impl Session {
    pub fn load(cfg: &Config, path: &Path, sample_rate: f64) -> Result<Session, String> {
        let opened = Opened::read(path)?;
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
        let saved = if notice.is_some() { None } else { nes.save_data() };
        Ok(Session { nes, title, id, mapper, auto_region, region_source, notice, patch, warning, base, saved })
    }

    /// Écrit la pile de la cartouche ou la disquette si elle a changé.
    pub fn flush(&mut self) -> Result<(), String> {
        let now = self.nes.save_data();
        if now != self.saved {
            if let Some(d) = &now {
                config::write_safely(&with_suffix(&self.base, "sav"), d).map_err(|e| format!("sauvegarde impossible : {e}"))?;
            }
            self.saved = now;
        }
        Ok(())
    }

    /// Emplacement 0 : la dernière partie, gardée à chaque sortie du jeu.
    pub fn save_slot(&mut self, slot: usize, image: &[u8]) -> Result<PathBuf, String> {
        let data = self.nes.save_state();
        config::write_safely(&state_path(&self.base, slot), &data).map_err(|e| format!("sauvegarde impossible : {e}"))?;
        let picture = with_suffix(&self.base, &format!("etat{slot}.png"));
        let mut png = std::io::Cursor::new(Vec::new());
        let kind = image::ColorType::Rgba8;
        if image::write_buffer_with_format(&mut png, image, 256, 240, kind, image::ImageFormat::Png).is_ok() {
            let _ = config::write_safely(&picture, png.get_ref());
        }
        Ok(picture)
    }
    pub fn load_slot(&mut self, slot: usize) -> Result<(), String> {
        let data = fs::read(state_path(&self.base, slot)).map_err(|_| "emplacement vide".to_string())?;
        self.nes.load_state(&data).map_err(str::to_string)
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
    fn titres_lisibles() {
        assert_eq!(clean_title("Legend of Zelda, The (U) (PRG0) [!]"), "The Legend of Zelda");
        assert_eq!(clean_title("Zelda_no_Densetsu FR"), "Zelda no Densetsu FR");
        assert_eq!(clean_title("(essai)"), "(essai)");
    }
}
