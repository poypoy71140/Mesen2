//! Lecture des fichiers de jeu : .nes, .fds, .zip, .7z, avec correctifs.

use std::io::{Cursor, Read};

use crate::board::{Board, BoardConfig, Mirror};
use crate::cart::Mapper;
use crate::db;
use crate::mappers::{self, fds::Fds};
use crate::patch;
use crate::region::Region;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Expansion {
    Standard,
    /// Multitap de la NES : les manettes 3 et 4 suivent les deux premières.
    FourScore,
    /// Multitap de la Famicom : les manettes 3 et 4 passent par la prise d'extension.
    FamicomFour,
    Zapper,
}

/// Jeu prêt à être inséré dans la console.
pub struct Game {
    pub board: Board,
    pub mapper: Box<dyn Mapper>,
    pub expansion: Expansion,
    pub crc: u32,
    pub mapper_id: u16,
    pub region: Region,
    /// Pourquoi cette région, pour l'affichage.
    pub region_source: &'static str,
    /// Contenu initial de la RAM à pile.
    pub save: Option<Vec<u8>>,
}

const MAX_FILE: u64 = 64 << 20;

pub fn is_game(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".nes") || n.ends_with(".fds")
}
pub fn is_archive(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".zip") || n.ends_with(".7z")
}

/// Un fichier dans une archive : son nom, sa taille, son empreinte si l'archive la donne, et son début.
pub struct Inside {
    pub name: String,
    pub size: u64,
    pub crc: u32,
    pub head: Vec<u8>,
}
/// Sommaire d'une archive, pour les seuls noms voulus. Le début des fichiers n'est lu que dans un
/// zip : un 7z demanderait de tout décompresser.
pub fn peek(name: &str, mut r: impl Read + std::io::Seek, keep: &dyn Fn(&str) -> bool, head: usize) -> Vec<Inside> {
    if name.to_ascii_lowercase().ends_with(".7z") {
        let Ok(len) = r.seek(std::io::SeekFrom::End(0)) else { return Vec::new() };
        let Ok(z) = sevenz_rust::SevenZReader::new(r, len, sevenz_rust::Password::empty()) else { return Vec::new() };
        let files = z.archive().files.iter().filter(|e| !e.is_directory() && keep(e.name()));
        return files.map(|e| Inside { name: short(e.name()), size: e.size(), crc: e.crc as u32, head: Vec::new() }).collect();
    }
    let Ok(mut zip) = zip::ZipArchive::new(r) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let Ok(f) = zip.by_index(i) else { continue };
        if f.is_file() && keep(f.name()) {
            let mut e = Inside { name: short(f.name()), size: f.size(), crc: f.crc32(), head: Vec::new() };
            let _ = f.take(head as u64).read_to_end(&mut e.head);
            out.push(e);
        }
    }
    out
}
fn short(name: &str) -> String {
    name.rsplit(['/', '\\']).next().unwrap_or("").to_string()
}

/// Cherche dans une archive zip un BIOS de lecteur de disquettes (8 Ko).
pub fn zip_disk_bios(data: Vec<u8>) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    (0..zip.len()).find_map(|i| {
        let f = zip.by_index(i).ok().filter(|f| f.is_file() && f.size() == 8192)?;
        let mut d = Vec::new();
        f.take(8192).read_to_end(&mut d).ok()?;
        is_disk_bios(&d).then_some(d)
    })
}
/// Les versions connues du BIOS, reconnues à leur empreinte.
pub fn is_disk_bios(d: &[u8]) -> bool {
    matches!(crc32fast::hash(d), 0x5E60_7DCF | 0x4DF2_4A6C)
}

/// Empreinte d'un fichier de jeu, pour nommer ses sauvegardes.
pub fn fingerprint(data: &[u8]) -> u32 {
    crc32fast::hash(data)
}

/// Extrait les jeux d'un fichier : (nom, contenu). Une archive peut en contenir plusieurs ;
/// `keep` dit quels noms y sont des jeux.
pub fn open(name: &str, data: Vec<u8>, keep: &dyn Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(|_| "archive zip abîmée")?;
        let mut out = Vec::new();
        for i in 0..zip.len() {
            let Ok(f) = zip.by_index(i) else { continue };
            if f.is_file() && keep(f.name()) {
                let short = short(f.name());
                let mut d = Vec::new();
                if f.take(MAX_FILE).read_to_end(&mut d).is_ok() {
                    out.push((short, d));
                }
            }
        }
        Ok(out)
    } else if lower.ends_with(".7z") {
        let len = data.len() as u64;
        let mut z = sevenz_rust::SevenZReader::new(Cursor::new(data), len, sevenz_rust::Password::empty())
            .map_err(|_| "archive 7z abîmée")?;
        let mut out = Vec::new();
        z.for_each_entries(|e, r| {
            let mut d = Vec::new();
            if !e.is_directory() && keep(e.name()) {
                r.take(MAX_FILE).read_to_end(&mut d)?;
                out.push((short(e.name()), d));
            } else {
                // Les fichiers se suivent : il faut passer celui-ci pour lire le suivant.
                std::io::copy(r, &mut std::io::sink())?;
            }
            Ok(true)
        })
        .map_err(|_| "archive 7z abîmée")?;
        Ok(out)
    } else {
        Ok(vec![(name.to_string(), data)])
    }
}

pub struct Extras<'a> {
    /// Le jeu avant correctif : une traduction garde sa vitesse et sa cartouche.
    pub original: Option<&'a [u8]>,
    pub save: Option<Vec<u8>>,
    pub disk_bios: Option<&'a [u8]>,
}

pub fn load(name: &str, data: &[u8], ex: Extras) -> Result<Game, String> {
    if data.starts_with(b"NES\x1a") {
        load_ines(name, data, ex)
    } else if data.starts_with(b"FDS\x1a") || data.starts_with(b"\x01*NINTENDO-HVC*") {
        load_disk(data, ex)
    } else {
        Err("ce fichier n'est pas un jeu NES".into())
    }
}

fn load_disk(data: &[u8], ex: Extras) -> Result<Game, String> {
    let bios = ex.disk_bios.ok_or("il manque le BIOS du lecteur de disquettes (disksys.rom)")?;
    if bios.len() != 8192 {
        return Err("le BIOS du lecteur de disquettes doit faire 8 Ko".into());
    }
    // Sauvegarde : disque entier, ou correctif IPS comme ceux de Mesen.
    let saved = ex.save.and_then(|s| if s.starts_with(b"PATCH") { patch::apply(data, &s) } else { Some(s) });
    let disk = saved.as_deref().and_then(Fds::new).or_else(|| Fds::new(data)).ok_or("disquette vide ou abîmée")?;
    let board = Board::new(BoardConfig {
        prg: bios.to_vec(),
        chr: Vec::new(),
        chr_ram: 0x2000,
        wram: 0x8000,
        battery: false,
        mirror: Mirror::Vertical,
        submapper: 0,
        bus_conflicts: false,
    });
    Ok(Game {
        board,
        mapper: Box::new(disk),
        expansion: Expansion::Standard,
        crc: crc32fast::hash(data),
        mapper_id: 20,
        region: Region::Ntsc,
        region_source: "disquette japonaise",
        save: None,
    })
}

fn rom_size(low: u8, high: u8, unit: usize) -> usize {
    if high == 15 {
        1usize.checked_shl(low as u32 >> 2).unwrap_or(usize::MAX).saturating_mul((low as usize & 3) * 2 + 1)
    } else {
        ((high as usize) << 8 | low as usize) * unit
    }
}
fn ram_size(n: u8) -> usize {
    if n == 0 { 0 } else { 64 << n }
}

/// Ce que dit un fichier .nes : en-tête, tailles, et fiche de la base de jeux.
struct Ines<'a> {
    h: [u8; 16],
    nes2: bool,
    h7: u8,
    body: &'a [u8],
    prg_len: usize,
    chr_len: usize,
    crc: u32,
    known: Option<db::Entry>,
}

fn read_ines(data: &[u8]) -> Result<Ines<'_>, String> {
    let h: [u8; 16] = data.get(..16).ok_or("fichier trop court")?.try_into().unwrap();
    let nes2 = h[7] & 0x0C == 8;
    // Vieux fichiers : du texte (« DiskDude! ») traîne dans les octets 7 à 15.
    let dirty = !nes2 && h[12..16] != [0; 4];
    let h7 = if dirty { 0 } else { h[7] };

    let start = 16 + if h[6] & 4 != 0 { 512 } else { 0 };
    let body = data.get(start..).filter(|b| !b.is_empty()).ok_or("fichier de jeu vide")?;
    let mut prg_len = if nes2 { rom_size(h[4], h[9] & 15, 0x4000) } else { if h[4] == 0 { 256 * 0x4000 } else { h[4] as usize * 0x4000 } };
    let mut chr_len = if nes2 { rom_size(h[5], h[9] >> 4, 0x2000) } else { h[5] as usize * 0x2000 };
    // On cherche dans la base avec la taille annoncée, puis avec tout le fichier.
    let declared = prg_len.saturating_add(chr_len).min(body.len());
    let mut crc = crc32fast::hash(&body[..declared]);
    let mut known = db::find(crc);
    if known.is_none() && declared != body.len() {
        let all = crc32fast::hash(body);
        if let Some(e) = db::find(all) {
            crc = all;
            known = Some(e);
        }
    }
    let known = known.filter(|e| e.prg > 0);
    if let Some(e) = &known {
        if e.prg + e.chr <= body.len() {
            (prg_len, chr_len) = (e.prg, e.chr);
        }
    }
    prg_len = prg_len.min(body.len());
    chr_len = chr_len.min(body.len() - prg_len);
    Ok(Ines { h, nes2, h7, body, prg_len, chr_len, crc, known })
}

fn load_ines(name: &str, data: &[u8], ex: Extras) -> Result<Game, String> {
    let save = ex.save;
    let Ines { h, nes2, h7, body, prg_len, chr_len, crc, mut known } = read_ines(data)?;
    // Une traduction n'est pas dans la base, mais le jeu d'origine y est souvent.
    let original = ex.original.and_then(|d| read_ines(d).ok());
    let region = original.as_ref().map(|o| region_of(name, &o.h, o.nes2, o.known.as_ref(), &o.body[..o.prg_len]));
    if let Some(o) = original.filter(|o| known.is_none() && o.h[4..] == h[4..]) {
        known = o.known;
    }
    let mut prg = body[..prg_len].to_vec();
    if !prg.len().is_power_of_two() {
        // Une puce incomplète se répète dans l'espace d'adresses.
        let pad = prg.len().div_ceil(0x2000) * 0x2000;
        prg.resize(pad, 0xFF);
    }
    let chr = body[prg_len..prg_len + chr_len].to_vec();

    let mut id = (h[6] >> 4) as u16 | (h7 & 0xF0) as u16 | if nes2 { (h[8] as u16 & 15) << 8 } else { 0 };
    let mut sub = if nes2 { h[8] >> 4 } else { 0 };
    let mut battery = h[6] & 2 != 0;
    let mut mirror = match h[6] & 9 {
        0 => Mirror::Horizontal,
        1 => Mirror::Vertical,
        _ => Mirror::FourScreen,
    };
    if id == 30 && h[6] & 9 == 8 {
        mirror = Mirror::ScreenA;
    }
    let (mut chr_ram, mut wram) = if nes2 {
        (ram_size(h[11] & 15) + ram_size(h[11] >> 4), ram_size(h[10] & 15) + ram_size(h[10] >> 4))
    } else {
        let w = match id {
            5 => 0x10000,
            153 | 178 => 0x8000,
            1 if prg.len() > 0x40000 => 0x8000,
            _ => 0x2000,
        };
        (if chr.is_empty() { 0x2000 } else { 0 }, w)
    };
    let mut conflicts = matches!(id, 2 | 3 | 7) && nes2 && sub == 2;
    let mut expansion = Expansion::Standard;
    if nes2 {
        expansion = input(h[15] & 0x3F);
    }
    if let Some(e) = &known {
        id = e.mapper;
        sub = e.submapper.unwrap_or(sub);
        if e.submapper.is_some() || e.chr_ram > 0 {
            chr_ram = e.chr_ram;
        }
        if e.submapper.is_some() || e.wram + e.sram > 0 {
            wram = e.wram + e.sram;
        }
        battery = e.battery || battery && e.submapper.is_none();
        mirror = e.mirror.unwrap_or(mirror);
        conflicts = e.bus_conflicts.unwrap_or(conflicts);
        expansion = input(e.input);
        if e.vs {
            return Err("les bornes d'arcade Vs. System ne sont pas encore gérées".into());
        }
    }
    // Tailles imposées par la carte quand rien ne les donne.
    if chr.is_empty() && chr_ram == 0 {
        chr_ram = 0x2000;
    }
    chr_ram = match id {
        13 => chr_ram.max(0x4000),
        30 => chr_ram.max(0x8000),
        77 => 0x2000,
        74 | 191 | 192 | 194 | 195 => chr_ram.max(0x2000),
        119 => chr_ram.max(0x2000),
        _ => chr_ram,
    };
    if matches!(id, 11 | 148 | 77) || id == 144 || matches!(id, 2 | 3) && sub == 2 {
        conflicts = id != 11 && id != 144;
    }

    let (region, region_source) = region.unwrap_or_else(|| region_of(name, &h, nes2, known.as_ref(), &prg));
    let mapper = mappers::create(id, sub, save.as_deref())
        .ok_or_else(|| format!("cartouche de type {id} pas encore gérée"))?;
    if h[6] & 4 != 0 && wram < 0x2000 {
        wram = 0x2000;
    }
    // Un petit banc de RAM est tout de même visible sur toute la fenêtre.
    if wram > 0 {
        wram = wram.max(0x2000);
    }
    let mut board = Board::new(BoardConfig {
        prg,
        chr,
        chr_ram,
        wram,
        battery,
        mirror,
        submapper: sub,
        bus_conflicts: conflicts,
    });
    if h[6] & 4 != 0 {
        board.wram_bytes_mut()[0x1000..0x1200].copy_from_slice(&data[16..528]);
    }
    let save = if mapper.save_data().is_some() { None } else { save.filter(|_| battery) };
    Ok(Game { board, mapper, expansion, crc, mapper_id: id, region, region_source, save })
}

fn input(kind: u8) -> Expansion {
    match kind {
        2 => Expansion::FourScore,
        3 => Expansion::FamicomFour,
        7..=9 => Expansion::Zapper,
        _ => Expansion::Standard,
    }
}

/// L'en-tête des fichiers .nes ment souvent sur la région : on recoupe les indices,
/// du plus sûr au moins sûr.
fn region_of(name: &str, h: &[u8; 16], nes2: bool, known: Option<&db::Entry>, prg: &[u8]) -> (Region, &'static str) {
    if let Some(e) = known {
        return (e.region, "base de jeux");
    }
    if let Some(r) = signature(prg) {
        return (r, "contenu du jeu");
    }
    if nes2 {
        match h[12] & 3 {
            1 => return (Region::Pal, "en-tête du fichier"),
            3 => return (Region::Dendy, "en-tête du fichier"),
            0 => return (Region::Ntsc, "en-tête du fichier"),
            _ => {}
        }
    } else if h[9] == 1 && h[10..16] == [0; 6] {
        return (Region::Pal, "en-tête du fichier");
    }
    if let Some(r) = region_from_name(name) {
        return (r, "nom du fichier");
    }
    (Region::Ntsc, "réglage habituel")
}

/// Indications entre parenthèses des noms No-Intro et GoodNES. « (FR) » désigne une
/// traduction, le plus souvent d'un jeu américain : elle ne change pas la vitesse.
pub fn region_from_name(name: &str) -> Option<Region> {
    let mut pal = false;
    for tag in name.split('(').skip(1).filter_map(|p| p.split(')').next()) {
        for w in tag.split(',').map(|w| w.trim().to_ascii_lowercase()) {
            match w.as_str() {
                "usa" | "japan" | "world" | "u" | "j" | "ju" | "ue" | "jue" | "w" | "ntsc" | "canada" | "korea" => {
                    return Some(Region::Ntsc)
                }
                "europe" | "e" | "pal" | "france" | "germany" | "spain" | "italy" | "sweden" | "australia" | "uk"
                | "united kingdom" | "scandinavia" | "netherlands" | "g" => pal = true,
                "russia" => return Some(Region::Dendy),
                _ => {}
            }
        }
    }
    pal.then_some(Region::Pal)
}

/// Réglages propres à la version européenne de Super Mario Bros. : reconnaît les
/// hacks bâtis sur elle, même si leur nom et leur en-tête n'en disent rien.
fn signature(prg: &[u8]) -> Option<Region> {
    const SMB_EUROPE: [(usize, u8); 12] =
        [(0xE5, 0xD1), (0x108, 0x11), (0x398, 0x4D), (0x39B, 0x31), (0x3A6, 0xB4), (0x4FE, 0x2C), (0x53D, 0xC8), (0x65B, 0x35), (0x74C, 0x3B), (0x1137, 0x70), (0x11A3, 0x89), (0x14AB, 0x90)];
    let hits = SMB_EUROPE.iter().filter(|(at, v)| prg.get(*at) == Some(v)).count();
    (prg.len() == 0x8000 && hits >= 9).then_some(Region::Pal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_selon_le_nom() {
        let r = region_from_name;
        assert_eq!(r("Jeu (Europe) (Rev A).nes"), Some(Region::Pal));
        assert_eq!(r("Jeu (USA, Europe).nes"), Some(Region::Ntsc));
        assert_eq!(r("Legend of Zelda, The (FR) (1.0).nes"), None);
        assert_eq!(r("Jeu.nes"), None);
    }
}
