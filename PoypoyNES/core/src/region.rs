//! Cadences des trois familles de consoles.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    /// États-Unis et Japon : 60,0988 images par seconde.
    Ntsc,
    /// Europe : 50,0070 images par seconde.
    Pal,
    /// Clones de l'Est : 50 images par seconde, son proche du NTSC.
    Dendy,
}

pub struct Timing {
    /// Fréquence du processeur en hertz.
    pub cpu_hz: f64,
    /// Horloges maîtres par cycle processeur et par point d'image.
    pub cpu_div: u64,
    pub ppu_div: u64,
    pub lines: i32,
    pub nmi_line: i32,
}

impl Region {
    pub const fn timing(self) -> Timing {
        match self {
            Region::Ntsc => Timing { cpu_hz: 1_789_772.727_27, cpu_div: 12, ppu_div: 4, lines: 262, nmi_line: 241 },
            Region::Pal => Timing { cpu_hz: 1_662_607.031_25, cpu_div: 16, ppu_div: 5, lines: 312, nmi_line: 241 },
            Region::Dendy => Timing { cpu_hz: 1_773_447.467, cpu_div: 15, ppu_div: 5, lines: 312, nmi_line: 291 },
        }
    }

    /// Images par seconde de la vraie console.
    pub fn fps(self) -> f64 {
        let t = self.timing();
        // En NTSC, une image sur deux a un point de moins.
        let dots = t.lines as f64 * 341.0 - if self == Region::Ntsc { 0.5 } else { 0.0 };
        t.cpu_hz * t.cpu_div as f64 / t.ppu_div as f64 / dots
    }
}
