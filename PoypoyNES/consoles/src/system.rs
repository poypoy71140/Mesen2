//! Reconnaître la console d'un jeu, et les fichiers que son constructeur garde pour lui.

use cdrom::cdtime::CdTime;
use cdrom::cue::TrackType;
use cdrom::reader::{CdRom, CdRomFileFormat};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum System {
    MasterSystem,
    GameGear,
    Sg1000,
    MegaDrive,
    Sega32X,
    MegaCd,
    Snes,
    GameBoy,
    GameBoyColor,
    GameBoyAdvance,
    PcEngine,
    PcEngineCd,
}

/// Début de fichier à lire pour reconnaître un jeu.
pub const HEAD: usize = 0x200;

impl System {
    /// D'après l'extension, et le contenu pour celles que tout le monde utilise.
    /// `head` : les premiers octets du fichier, `len` : sa taille.
    pub fn of(name: &str, head: &[u8], len: u64) -> Option<System> {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        let sega = head.get(0x100..0x110).is_some_and(|h| h.windows(4).any(|w| w == b"SEGA"));
        // Une image de CD sans son fichier « .cue » n'est pas une cartouche.
        let sega = sega && !head.starts_with(b"SEGADISCSYSTEM");
        let s32x = sega && head[0x100..0x110].windows(3).any(|w| w == b"32X");
        Some(match ext.as_str() {
            "sms" => System::MasterSystem,
            "gg" => System::GameGear,
            "sg" => System::Sg1000,
            "32x" => System::Sega32X,
            // « .md » est aussi le nom des fichiers de texte, « .bin » celui de n'importe quoi.
            "md" | "gen" | "bin" if s32x => System::Sega32X,
            "md" | "gen" | "bin" if sega => System::MegaDrive,
            "bin" if head.get(0xB2) == Some(&0x96) && head[3] == 0xEA => System::GameBoyAdvance,
            "gen" if len >= 0x4000 => System::MegaDrive,
            "smd" if len >= 0x4000 => System::MegaDrive,
            "sfc" | "smc" | "fig" | "swc" => System::Snes,
            "gb" => System::GameBoy,
            "gbc" => System::GameBoyColor,
            "gba" | "agb" => System::GameBoyAdvance,
            "pce" => System::PcEngine,
            _ => return None,
        })
    }
    /// Vrai si un fichier de ce nom peut être un jeu en cartouche.
    pub fn maybe(name: &str) -> bool {
        const ALL: [&str; 17] = [
            "sms", "gg", "sg", "32x", "md", "gen", "bin", "smd", "sfc", "smc", "fig", "swc", "gb", "gbc", "gba", "agb", "pce",
        ];
        name.rsplit_once('.').is_some_and(|n| ALL.iter().any(|e| n.1.eq_ignore_ascii_case(e)))
    }
    pub fn is_disc(name: &str) -> bool {
        name.rsplit_once('.').is_some_and(|n| ["cue", "chd"].iter().any(|e| n.1.eq_ignore_ascii_case(e)))
    }
    /// Console d'un CD, d'après ses premiers secteurs de données.
    pub fn of_disc(path: &Path) -> Option<System> {
        crate::guard(|| {
            let mut disc = CdRom::open(path, CdRomFileFormat::from_file_path(path)?).ok()?;
            let mut sector = vec![0; cdrom::BYTES_PER_SECTOR as usize];
            let data = disc.cue().tracks_iter().find(|t| t.track_type == TrackType::Data)?;
            let (number, start) = (data.number, data.pregap_len);
            for n in 0..2 {
                disc.read_sector(number, start + CdTime::from_sector_number(n), &mut sector).ok()?;
                let has = |what: &[u8]| sector.windows(what.len()).any(|w| w == what);
                if has(b"SEGADISCSYSTEM") {
                    return Some(System::MegaCd);
                }
                if has(b"PC Engine CD-ROM SYSTEM") {
                    return Some(System::PcEngineCd);
                }
            }
            None
        })
        .ok()
        .flatten()
    }
    /// Nombre de manettes que nos moteurs lisent.
    pub fn players(self) -> usize {
        match self {
            System::GameGear | System::GameBoy | System::GameBoyColor | System::GameBoyAdvance => 1,
            _ => 2,
        }
    }
}

/// Fichiers que le joueur doit fournir : ils appartiennent aux constructeurs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Firmware {
    MegaCdUsa,
    MegaCdJapan,
    MegaCdEurope,
    PcEngineCard,
    GameBoyAdvance,
    /// Puce ajoutée dans certaines cartouches de Super Nintendo.
    SnesChip(&'static str),
}
impl Firmware {
    /// Noms habituels, le premier étant celui à montrer au joueur.
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Firmware::MegaCdUsa => &["bios_CD_U.bin", "us_scd1_9210.bin", "us_scd2_9306.bin", "bios_CD_U_v110.bin"],
            Firmware::MegaCdJapan => &["bios_CD_J.bin", "jp_mcd1_9112.bin", "jp_mcd2_9212.bin"],
            Firmware::MegaCdEurope => &["bios_CD_E.bin", "eu_mcd1_9210.bin", "eu_mcd2_9303.bin", "eu_mcd2_9306.bin"],
            Firmware::PcEngineCard => &["syscard3.pce", "syscard3u.pce", "[BIOS] Super CD-ROM System (Japan) (v3.0).pce"],
            Firmware::GameBoyAdvance => &["gba_bios.bin", "gba.bin"],
            Firmware::SnesChip("dsp1") => &["dsp1b.rom", "dsp1.rom", "dsp1b.bin", "dsp1.bin"],
            Firmware::SnesChip("dsp2") => &["dsp2.rom", "dsp2.bin"],
            Firmware::SnesChip("dsp3") => &["dsp3.rom", "dsp3.bin"],
            Firmware::SnesChip("dsp4") => &["dsp4.rom", "dsp4.bin"],
            Firmware::SnesChip("st010") => &["st010.rom", "st010.bin"],
            Firmware::SnesChip("st011") => &["st011.rom", "st011.bin"],
            Firmware::SnesChip(_) => &["st018.rom", "st018.bin"],
        }
    }
    pub fn right_size(self, len: usize) -> bool {
        match self {
            Firmware::MegaCdUsa | Firmware::MegaCdJapan | Firmware::MegaCdEurope => len == 0x2_0000,
            Firmware::PcEngineCard => len == 0x4_0000 || len == 0x4_0200,
            Firmware::GameBoyAdvance => len == 0x4000,
            Firmware::SnesChip("st010" | "st011") => len == 0xD000,
            Firmware::SnesChip("st018") => len == 0x2_8000,
            Firmware::SnesChip(_) => len == 0x2000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_reconnue() {
        let mut head = vec![0; HEAD];
        assert_eq!(System::of("Jeu (USA).SFC", &head, 1 << 20), Some(System::Snes));
        assert_eq!(System::of("LISEZMOI.md", b"# Bonjour", 9), None);
        assert_eq!(System::of("dump.bin", &head, 1 << 20), None);
        head[0x100..0x10F].copy_from_slice(b"SEGA MEGA DRIVE");
        assert_eq!(System::of("Jeu.md", &head, 1 << 20), Some(System::MegaDrive));
        assert_eq!(System::of("Jeu.bin", &head, 1 << 20), Some(System::MegaDrive));
        head[0x100..0x110].copy_from_slice(b"SEGA 32X        ");
        assert_eq!(System::of("Jeu.bin", &head, 1 << 20), Some(System::Sega32X));
    }
}
