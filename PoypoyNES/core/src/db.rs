//! Base de jeux connus : corrige les en-têtes faux et donne la région.
//! Données tirées de la base de Mesen (Nestopia, NesCartDB, NewRisingSun).

use crate::board::Mirror;
use crate::region::Region;

static DATA: &[u8] = include_bytes!("../data/games.db");
const ROW: usize = 20;

pub struct Entry {
    pub mapper: u16,
    pub prg: usize,
    pub chr: usize,
    pub chr_ram: usize,
    /// RAM de travail et RAM à pile, en octets.
    pub wram: usize,
    pub sram: usize,
    pub battery: bool,
    pub mirror: Option<Mirror>,
    pub bus_conflicts: Option<bool>,
    pub submapper: Option<u8>,
    pub input: u8,
    pub region: Region,
    pub vs: bool,
}

pub fn find(crc: u32) -> Option<Entry> {
    let row = |i: usize| &DATA[i * ROW..(i + 1) * ROW];
    let key = |i: usize| u32::from_le_bytes(row(i)[..4].try_into().unwrap());
    let (mut lo, mut hi) = (0, DATA.len() / ROW);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if key(mid) < crc { lo = mid + 1 } else { hi = mid }
    }
    if lo >= DATA.len() / ROW || key(lo) != crc {
        return None;
    }
    let r = row(lo);
    let word = |i: usize| u16::from_le_bytes([r[i], r[i + 1]]);
    let kb = |i: usize| word(i) as usize * 1024;
    let f = r[16];
    Some(Entry {
        mapper: word(4),
        prg: kb(6),
        chr: kb(8),
        chr_ram: kb(10),
        wram: kb(12),
        sram: kb(14),
        battery: f & 1 != 0,
        mirror: match f >> 1 & 7 {
            0 => Some(Mirror::Horizontal),
            1 => Some(Mirror::Vertical),
            2 => Some(Mirror::ScreenA),
            3 => Some(Mirror::ScreenB),
            4 => Some(Mirror::FourScreen),
            _ => None,
        },
        bus_conflicts: match f >> 4 & 3 {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        },
        submapper: (r[17] != 255).then_some(r[17]),
        input: r[18],
        region: match r[19] {
            1 => Region::Pal,
            2 => Region::Dendy,
            _ => Region::Ntsc,
        },
        vs: f & 0x40 != 0,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn super_mario_bros_us_et_europe() {
        use crate::Region;
        assert_eq!(super::find(0xD445F698).unwrap().region, Region::Ntsc);
        assert_eq!(super::find(0x9A2DB086).unwrap().region, Region::Pal);
        assert!(super::find(1).is_none());
    }
}
