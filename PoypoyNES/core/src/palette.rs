//! Palette de la puce 2C02, celle de Mesen, déclinée pour les 8 accentuations.

const BASE: [u32; 64] = [
    0x666666, 0x002A88, 0x1412A7, 0x3B00A4, 0x5C007E, 0x6E0040, 0x6C0600, 0x561D00, 0x333500, 0x0B4800,
    0x005200, 0x004F08, 0x00404D, 0x000000, 0x000000, 0x000000, 0xADADAD, 0x155FD9, 0x4240FF, 0x7527FE,
    0xA01ACC, 0xB71E7B, 0xB53120, 0x994E00, 0x6B6D00, 0x388700, 0x0C9300, 0x008F32, 0x007C8D, 0x000000,
    0x000000, 0x000000, 0xFFFEFF, 0x64B0FF, 0x9290FF, 0xC676FF, 0xF36AFF, 0xFE6ECC, 0xFE8170, 0xEA9E22,
    0xBCBE00, 0x88D800, 0x5CE430, 0x45E082, 0x48CDDE, 0x4F4F4F, 0x000000, 0x000000, 0xFFFEFF, 0xC0DFFF,
    0xD3D2FF, 0xE8C8FF, 0xFBC2FF, 0xFEC4EA, 0xFECCC5, 0xF7D8A5, 0xE4E594, 0xCFEF96, 0xBDF4AB, 0xB3F3CC,
    0xB5EBF2, 0xB8B8B8, 0x000000, 0x000000
];

/// Couleurs 0xRRGGBB pour les 512 combinaisons (6 bits de couleur, 3 d'accentuation).
pub fn table() -> [u32; 512] {
    let mut out = [0; 512];
    for (i, o) in out.iter_mut().enumerate() {
        let c = BASE[i & 63];
        let mut rgb = [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32];
        // Chaque bit assombrit les deux autres couleurs ; $xE et $xF y échappent.
        if i & 15 < 14 {
            for bit in 0..3 {
                if i >> (6 + bit) & 1 != 0 {
                    (0..3).filter(|n| *n != bit).for_each(|n| rgb[n] *= 0.84);
                }
            }
        }
        *o = (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32;
    }
    out
}
