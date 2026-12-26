//! Réglages, dossiers, et reprise de ce qui existe déjà dans Mesen (en lecture seule).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "consoles-poypoy.ini";
/// Réglages de PoypoyNES, l'ancien nom de l'application.
const OLD_FILE: &str = "poypoynes.ini";
/// Ce qui appartient au joueur et suit une nouvelle version.
const KEPT: [&str; 5] = ["Sauvegardes", "Jaquettes", "Speedrun", "BIOS", "Favoris.txt"];

pub struct Config {
    dir: PathBuf,
    /// Ce qui a été repris d'une autre version au premier lancement, pour le journal.
    pub imported: Option<String>,
    values: BTreeMap<String, String>,
}

impl Config {
    /// Les réglages vivent à côté du programme, ou dans le dossier de l'utilisateur
    /// si l'endroit est protégé en écriture.
    pub fn open() -> Self {
        let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let dir = beside
            .filter(|d| {
                let probe = d.join(".consoles-poypoy-essai");
                let ok = fs::write(&probe, b"").is_ok();
                let _ = fs::remove_file(&probe);
                ok
            })
            .or_else(|| ["APPDATA", "HOME"].iter().find_map(|v| std::env::var_os(v)).map(|d| PathBuf::from(d).join("ConsolesPoypoy")))
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = fs::create_dir_all(&dir);
        let imported = if dir.join(FILE).is_file() { None } else { previous(&dir).map(|old| import(&old, &dir)) };
        let text = fs::read_to_string(dir.join(FILE)).unwrap_or_default();
        let values = text
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        Config { dir, imported, values }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn saves(&self) -> PathBuf {
        self.dir.join("Sauvegardes")
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }
    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.get(key).map_or(default, |v| v == "oui")
    }
    pub fn set(&mut self, key: &str, value: impl ToString) {
        // Une valeur sur plusieurs lignes casserait le fichier.
        let value = value.to_string().replace(['\n', '\r'], " ");
        if self.get(key) != Some(&value) {
            self.values.insert(key.to_string(), value);
            self.write();
        }
    }
    pub fn set_flag(&mut self, key: &str, on: bool) {
        self.set(key, if on { "oui" } else { "non" });
    }
    pub fn remove(&mut self, key: &str) {
        if self.values.remove(key).is_some() {
            self.write();
        }
    }
    fn write(&self) {
        let mut s = String::from("# Réglages de Consoles Poypoy\n");
        for (k, v) in &self.values {
            s += &format!("{k}={v}\n");
        }
        let _ = write_safely(&self.dir.join(FILE), s.as_bytes());
    }
}

/// Dernière version utilisée avant celle-ci : dans le même dossier, au-dessus, ou dans un dossier voisin.
fn previous(dir: &Path) -> Option<PathBuf> {
    let children = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
    if dir.join(OLD_FILE).is_file() {
        return Some(dir.join(OLD_FILE));
    }
    let mut dirs: Vec<PathBuf> = children(dir).collect();
    for up in dir.ancestors().skip(1).take(2) {
        dirs.push(up.to_path_buf());
        dirs.extend(children(up));
    }
    dirs.extend(["APPDATA", "HOME"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("PoypoyNES")));
    let files = dirs.iter().filter(|d| *d != dir).flat_map(|d| [d.join(FILE), d.join(OLD_FILE)]).filter(|f| f.is_file());
    files.max_by_key(|f| fs::metadata(f).and_then(|m| m.modified()).ok())
}
/// Copie les réglages et les parties d'une autre version ; elle-même n'est pas touchée.
fn import(old: &Path, dir: &Path) -> String {
    let from = old.parent().unwrap_or(dir);
    let mut failed = 0;
    let mut copied = 0;
    if from != dir {
        for k in KEPT {
            copy_all(&from.join(k), &dir.join(k), &mut copied, &mut failed);
        }
    }
    if fs::copy(old, dir.join(FILE)).is_err() {
        failed += 1;
    }
    let what = from.file_name().unwrap_or_default().to_string_lossy();
    let problem = if failed > 0 { format!(", {failed} fichiers NON COPIÉS") } else { String::new() };
    format!("Réglages et parties repris du dossier « {what} » : {copied} fichiers copiés{problem}")
}
/// Ne remplace jamais un fichier déjà présent.
fn copy_all(from: &Path, to: &Path, copied: &mut usize, failed: &mut usize) {
    if from.is_dir() {
        let _ = fs::create_dir_all(to);
        for e in fs::read_dir(from).into_iter().flatten().flatten() {
            copy_all(&e.path(), &to.join(e.file_name()), copied, failed);
        }
    } else if from.is_file() && !to.exists() {
        match fs::copy(from, to) {
            Ok(_) => *copied += 1,
            Err(_) => *failed += 1,
        }
    }
}

/// Écrit à côté puis renomme : une coupure de courant ne détruit pas l'ancien fichier.
pub fn write_safely(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

/// Dossier de Mesen, s'il est installé sur ce PC.
pub fn mesen_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)?;
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    [home.join("Documents/Mesen2"), home.join("OneDrive/Documents/Mesen2"), home.join(".config/Mesen2")]
        .into_iter()
        .chain(beside)
        .find(|d| d.join("settings.json").is_file())
}

/// Lit une chaîne dans les réglages JSON de Mesen.
pub fn mesen_setting(dir: &Path, key: &str) -> Option<String> {
    json_string(&fs::read_to_string(dir.join("settings.json")).ok()?, key)
}
fn json_string(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut it = rest.chars();
    loop {
        match it.next()? {
            '"' => return Some(out).filter(|s| !s.is_empty()),
            '\\' => match it.next()? {
                'u' => {
                    let hex: String = it.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parties_reprises_de_poypoynes() {
        let root = std::env::temp_dir().join(format!("consoles-poypoy-{}", std::process::id()));
        let (old, new) = (root.join("Emulateur Poypoy"), root.join("Consoles Poypoy 0.4.0"));
        fs::create_dir_all(old.join("Sauvegardes")).unwrap();
        fs::create_dir_all(new.join("Sauvegardes")).unwrap();
        fs::write(old.join(OLD_FILE), "volume=40\necran_cache_100hz=oui\n").unwrap();
        fs::write(old.join("Sauvegardes/Jeu.sav"), "ancien").unwrap();
        fs::write(old.join("Sauvegardes/Autre.sav"), "ancien").unwrap();
        fs::write(new.join("Sauvegardes/Autre.sav"), "nouveau").unwrap();
        let found = previous(&new).unwrap();
        assert_eq!(found, old.join(OLD_FILE));
        assert!(import(&found, &new).contains("1 fichiers copiés"));
        let read = |p: PathBuf| fs::read_to_string(p).unwrap();
        assert_eq!(read(new.join(FILE)), read(old.join(OLD_FILE)));
        assert_eq!(read(new.join("Sauvegardes/Jeu.sav")), "ancien");
        assert_eq!(read(new.join("Sauvegardes/Autre.sav")), "nouveau");
        assert_eq!(read(old.join("Sauvegardes/Jeu.sav")), "ancien");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dossier_des_jeux_de_mesen() {
        let t = r#"{ "OverrideGameFolder": true, "GameFolder": "C:\\Jeux\\T\u00e9l\u00e9\\roms", "AviFolder": "" }"#;
        assert_eq!(json_string(t, "GameFolder").unwrap(), "C:\\Jeux\\Télé\\roms");
        assert_eq!(json_string(t, "AviFolder"), None);
    }
}
