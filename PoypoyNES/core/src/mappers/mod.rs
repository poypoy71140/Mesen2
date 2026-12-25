//! Choix du circuit d'après son numéro de « mapper ».

pub mod fds;
mod konami;
mod latch;
mod misc;
mod mmc3;
mod nintendo;

use crate::cart::Mapper;

/// Circuits reconnus par `latch.rs`.
const LATCH: &[u16] = &[
    0, 2, 3, 7, 11, 13, 15, 30, 34, 38, 39, 41, 46, 57, 58, 60, 61, 62, 66, 70, 71, 72, 77, 78, 79, 86, 87, 89, 92,
    93, 94, 97, 101, 107, 113, 132, 133, 140, 144, 145, 146, 147, 148, 149, 150, 152, 164, 177, 178, 180, 184, 185,
    200, 201, 202, 203, 204, 212, 213, 225, 226, 227, 228, 229, 230, 231, 232, 234, 240, 241, 242, 243, 244, 246, 255,
];
const MMC3: &[u16] = &[
    4, 12, 37, 44, 45, 47, 49, 52, 74, 76, 88, 95, 115, 118, 119, 154, 191, 192, 194, 195, 205, 206, 245,
];

/// `save` : sauvegarde existante, pour les puces qui ont leur propre mémoire.
pub fn create(id: u16, sub: u8, save: Option<&[u8]>) -> Option<Box<dyn Mapper>> {
    let save = save.unwrap_or(&[]);
    Some(match id {
        1 | 155 => Box::new(nintendo::Mmc1::new(id == 155)),
        5 => Box::new(nintendo::Mmc5::default()),
        9 | 10 => Box::new(nintendo::Mmc2::new(id == 10)),
        16 | 153 | 157 | 159 => {
            let mut m = misc::Bandai::new(id, sub);
            m.load(save);
            Box::new(m)
        }
        18 => Box::new(misc::Ss88006::default()),
        19 | 210 => {
            let mut m = misc::Namco::new(id, sub);
            m.load(save);
            Box::new(m)
        }
        21 | 22 | 23 | 25 | 27 => Box::new(konami::Vrc24::new(id, sub)),
        24 | 26 => Box::new(konami::Vrc6::new(id)),
        32 => Box::new(misc::G101::default()),
        33 | 48 => Box::new(misc::Tc0190::new(id == 48)),
        40 | 42 | 50 | 112 | 163 => Box::new(misc::Counter::new(id)),
        64 | 158 => Box::new(misc::Rambo1::new(id)),
        65 => Box::new(misc::H3001::default()),
        67 => Box::new(misc::Sunsoft3::default()),
        68 => Box::new(misc::Sunsoft4::default()),
        69 => Box::new(misc::Fme7::default()),
        73 => Box::new(konami::Vrc3::default()),
        75 | 151 => Box::new(konami::Vrc1::default()),
        80 | 82 | 207 => {
            let mut m = misc::TaitoX::new(id);
            m.load(save);
            Box::new(m)
        }
        85 => Box::new(konami::Vrc7::default()),
        _ if LATCH.contains(&id) => Box::new(latch::Latch::new(id)),
        _ if MMC3.contains(&id) => Box::new(mmc3::Mmc3::new(id)),
        _ => return None,
    })
}
