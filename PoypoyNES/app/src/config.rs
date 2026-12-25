//! Réglages, dossiers, et reprise de ce qui existe déjà dans Mesen (en lecture seule).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Config {
    dir: PathBuf,
    values: BTreeMap<String, String>,
}

impl Config {
    /// Les réglages vivent à côté du programme, ou dans le dossier de l'utilisateur
    /// si l'endroit est protégé en écriture.
    pub fn open() -> Self {
        let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let dir = beside
            .filter(|d| {
                let probe = d.join(".poypoynes-essai");
                let ok = fs::write(&probe, b"").is_ok();
                let _ = fs::remove_file(&probe);
                ok
            })
            .or_else(|| ["APPDATA", "HOME"].iter().find_map(|v| std::env::var_os(v)).map(|d| PathBuf::from(d).join("PoypoyNES")))
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = fs::create_dir_all(&dir);
        let text = fs::read_to_string(dir.join("poypoynes.ini")).unwrap_or_default();
        let values = text
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        Config { dir, values }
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
        let mut s = String::from("# Réglages de PoypoyNES\n");
        for (k, v) in &self.values {
            s += &format!("{k}={v}\n");
        }
        let _ = write_safely(&self.dir.join("poypoynes.ini"), s.as_bytes());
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
    fn dossier_des_jeux_de_mesen() {
        let t = r#"{ "OverrideGameFolder": true, "GameFolder": "C:\\Jeux\\T\u00e9l\u00e9\\roms", "AviFolder": "" }"#;
        assert_eq!(json_string(t, "GameFolder").unwrap(), "C:\\Jeux\\Télé\\roms");
        assert_eq!(json_string(t, "AviFolder"), None);
    }
}
