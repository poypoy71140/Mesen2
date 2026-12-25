//! Liste des jeux du dossier, chargement et sauvegardes.

use crate::config::{self, Config};
use nes_core::nes::Nes;
use nes_core::rom::{self, Extras};
use nes_core::Region;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const SLOTS: usize = 4;

pub struct Entry {
    pub name: String,
    /// Sous-dossier, pour distinguer deux jeux du même nom.
    pub folder: String,
    pub path: PathBuf,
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
                out.push(Entry { name: stem(&path), folder, path });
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

impl Session {
    pub fn load(cfg: &Config, path: &Path, sample_rate: f64) -> Result<Session, String> {
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let data = fs::read(path).map_err(|e| format!("impossible de lire {file} : {e}"))?;
        let (inner, data) = rom::open(&file, data)?.into_iter().next().ok_or("aucun jeu NES dans cette archive")?;

        // Correctif du même nom, comme le fait Mesen.
        let patch = ["ips", "bps"].iter().find_map(|x| fs::read(path.with_extension(x)).ok());
        let id = rom::fingerprint(&data) ^ patch.as_deref().map_or(0, rom::fingerprint);
        let title = stem(path);
        let safe: String = title.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        let base = cfg.saves().join(format!("{safe} [{id:08X}]"));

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
        let game = rom::load(&inner, &data, Extras { patch: patch.as_deref(), save, disk_bios: bios.as_deref() })?;
        let (auto_region, region_source, mapper) = (game.region, game.region_source, game.mapper_id);
        let region = region_choice(cfg, id).unwrap_or(auto_region);
        let nes = Nes::new(game, region, sample_rate);
        if nes.save_data().is_none() {
            notice = None;
        }
        // Une sauvegarde reprise de Mesen est recopiée chez nous dès la première écriture.
        let saved = if notice.is_some() { None } else { nes.save_data() };
        Ok(Session { nes, title, id, mapper, auto_region, region_source, notice, base, saved })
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

    fn slot_path(&self, slot: usize) -> PathBuf {
        with_suffix(&self.base, &format!("etat{}", slot + 1))
    }
    pub fn save_slot(&mut self, slot: usize) -> Result<(), String> {
        let data = self.nes.save_state();
        config::write_safely(&self.slot_path(slot), &data).map_err(|e| format!("sauvegarde impossible : {e}"))
    }
    pub fn load_slot(&mut self, slot: usize) -> Result<(), String> {
        let data = fs::read(self.slot_path(slot)).map_err(|_| format!("l'emplacement {} est vide", slot + 1))?;
        self.nes.load_state(&data).map_err(str::to_string)
    }
    /// « vide », « il y a 5 min »…
    pub fn slot_label(&self, slot: usize) -> String {
        let when = fs::metadata(self.slot_path(slot)).and_then(|m| m.modified());
        when.map_or("vide".into(), |t| age(SystemTime::now().duration_since(t).map_or(0, |d| d.as_secs())))
    }
}

fn age(s: u64) -> String {
    match s {
        0..=59 => "à l'instant".into(),
        60..=3599 => format!("il y a {} min", s / 60),
        3600..=86_399 => format!("il y a {} h", s / 3600),
        _ => format!("il y a {} j", s / 86_400),
    }
}
/// Ajoute une extension sans toucher aux points déjà présents dans le nom.
fn with_suffix(base: &Path, ext: &str) -> PathBuf {
    let mut s = base.as_os_str().to_os_string();
    s.push(".");
    s.push(ext);
    s.into()
}
