//! Journal des essais : tout ce qui aide à retrouver l'origine d'un défaut.
//!
//! Il reste sur le PC, dans `Journal/journal.txt` ; celui de la fois d'avant est
//! gardé à côté. Aucun chemin complet n'y est écrit, pour ne pas y mettre le nom
//! de session Windows.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Dernière ligne d'une session terminée normalement.
const END: &str = "Fermeture.";
const MAX_LINES: usize = 30_000;

struct Journal {
    dir: PathBuf,
    file: Option<File>,
    lines: Vec<String>,
}

static JOURNAL: Mutex<Option<Journal>> = Mutex::new(None);

pub fn open(dir: &Path) {
    let dir = dir.join("Journal");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("journal.txt");
    let clean = fs::read_to_string(&path).map_or(true, |t| t.trim_end().ends_with(END));
    let _ = fs::rename(&path, dir.join("journal-precedent.txt"));
    let file = File::create(&path).ok();
    if let Ok(mut j) = JOURNAL.lock() {
        *j = Some(Journal { dir, file, lines: Vec::new() });
    }
    log(format!("Consoles Poypoy {}, le {}", env!("CARGO_PKG_VERSION"), chrono::Local::now().format("%d/%m/%Y")));
    if !clean {
        log("La fois d'avant, Consoles Poypoy ne s'est pas fermé normalement : voir journal-precedent.txt.");
    }
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string());
        let what = what.or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        log(format!("PLANTAGE : {what} ({place})"));
    }));
}

pub fn log(text: impl AsRef<str>) {
    // Un plantage pendant une écriture ne doit pas en cacher un autre : on n'attend pas.
    let Ok(mut guard) = JOURNAL.try_lock().or_else(|_| JOURNAL.lock()) else { return };
    let Some(j) = guard.as_mut() else { return };
    if j.lines.len() >= MAX_LINES {
        return;
    }
    let line = format!("{} {}", chrono::Local::now().format("%H:%M:%S"), text.as_ref().replace('\n', " "));
    if let Some(f) = &mut j.file {
        let _ = writeln!(f, "{line}");
    }
    j.lines.push(line);
}

pub fn close() {
    log(END);
}
pub fn folder() -> Option<PathBuf> {
    JOURNAL.lock().ok()?.as_ref().map(|j| j.dir.clone())
}
pub fn len() -> usize {
    JOURNAL.lock().ok().and_then(|j| j.as_ref().map(|j| j.lines.len())).unwrap_or(0)
}
/// Lignes `from..from + n`, pour l'écran.
pub fn lines(from: usize, n: usize) -> Vec<String> {
    let Ok(j) = JOURNAL.lock() else { return Vec::new() };
    j.as_ref().map(|j| j.lines.iter().skip(from).take(n).cloned().collect()).unwrap_or_default()
}
pub fn text() -> String {
    lines(0, MAX_LINES).join("\r\n")
}
pub fn previous() -> Option<String> {
    fs::read_to_string(folder()?.join("journal-precedent.txt")).ok()
}

/// Tout ce qu'il faut pour revoir un défaut signalé par le joueur.
pub struct Report {
    pub notes: String,
    /// Image du jeu en RGBA, et sa taille.
    pub image: Vec<u8>,
    pub size: (u32, u32),
    /// Dernières secondes de son, 48 kHz, gauche puis droite.
    pub sound: Vec<f32>,
    pub state: Vec<u8>,
}

/// Range le tout dans un seul fichier zip ; l'écriture se fait à part pour ne pas figer le jeu.
pub fn report(r: Report) -> Option<String> {
    let name = format!("Defaut {}.zip", chrono::Local::now().format("%Y-%m-%d %Hh%Mm%S"));
    let path = folder()?.join(&name);
    let journal = text();
    std::thread::spawn(move || {
        if let Err(e) = write_report(&path, &r, &journal) {
            log(format!("Défaut non enregistré : {e}"));
        }
    });
    Some(name)
}

fn write_report(path: &Path, r: &Report, journal: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut png, &r.image, r.size.0, r.size.1, image::ColorType::Rgba8, image::ImageFormat::Png)?;
    let mut z = zip::ZipWriter::new(File::create(path)?);
    let files: [(&str, Vec<u8>); 5] = [
        ("details.txt", r.notes.replace('\n', "\r\n").into_bytes()),
        ("journal.txt", journal.as_bytes().to_vec()),
        ("image.png", png.into_inner()),
        ("son.wav", wav(&r.sound)),
        ("partie.etat", r.state.clone()),
    ];
    for (name, data) in files {
        z.start_file(name, zip::write::SimpleFileOptions::default())?;
        z.write_all(&data)?;
    }
    z.finish()?;
    Ok(())
}

/// Fichier WAV à deux voies, valeurs gauche puis droite.
fn wav(sound: &[f32]) -> Vec<u8> {
    let n = sound.len() as u32 * 2;
    let mut o = Vec::with_capacity(44 + n as usize);
    o.extend(b"RIFF");
    o.extend((36 + n).to_le_bytes());
    o.extend(b"WAVEfmt ");
    for v in [16u32, 1 | 2 << 16, 48_000, 192_000, 4 | 16 << 16] {
        o.extend(v.to_le_bytes());
    }
    o.extend(b"data");
    o.extend(n.to_le_bytes());
    for v in sound {
        o.extend(((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    o
}
