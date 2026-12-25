//! La cartouche vue par le processeur et par le processeur d'image.

use crate::board::Board;
use crate::state::State;

/// Circuit de la cartouche : change les banques, compte les lignes, joue du son.
pub trait Mapper: Send {
    fn init(&mut self, b: &mut Board);
    /// Écriture en $4020-$FFFF, après celle en RAM de cartouche.
    fn write(&mut self, _b: &mut Board, _addr: u16, _v: u8) {}
    /// Lecture en $4020-$FFFF (`hooks.cpu_read`).
    fn read(&mut self, _b: &mut Board, _addr: u16) -> Option<u8> {
        None
    }
    /// À chaque cycle processeur (`hooks.cpu_clock`).
    fn cpu_clock(&mut self, _b: &mut Board) {}
    /// Nouvelle adresse sur le bus graphique (`hooks.ppu_bus`).
    fn ppu_bus(&mut self, _b: &mut Board, _addr: u16) {}
    /// Nombre de lignes d'image pendant lesquelles ce circuit ne peut pas demander
    /// d'interruption : le processeur d'image peut alors prendre du retard et le
    /// rattraper d'un bloc. Zéro impose le pas à pas. Ne sert qu'avec `hooks.ppu_bus`.
    fn quiet_lines(&self) -> u32 {
        0
    }
    /// Lecture graphique détournée (`hooks.ppu_read`).
    fn ppu_read(&mut self, _b: &mut Board, _addr: u16) -> Option<u8> {
        None
    }
    /// Écritures vers $2000-$3FFF, pour les circuits qui espionnent l'image.
    fn spy_ppu_write(&mut self, _b: &mut Board, _addr: u16, _v: u8) {}
    /// Niveau du son ajouté (`hooks.audio`), sur la même échelle que la console.
    fn audio(&mut self) -> f32 {
        0.0
    }
    fn reset(&mut self, _b: &mut Board) {}
    fn state(&mut self, s: &mut State);

    // Disquettes Famicom
    fn disk_sides(&self) -> usize {
        0
    }
    fn disk_side(&self) -> Option<usize> {
        None
    }
    fn set_disk_side(&mut self, _side: Option<usize>) {}
    /// Le BIOS vérifie l'en-tête du disque : occasion de mettre la bonne face.
    fn disk_header_check(&mut self, _want: [u8; 10]) {}
    fn end_frame(&mut self) {}
    /// Contenu à sauvegarder à la place de la RAM à pile.
    fn save_data(&self) -> Option<Vec<u8>> {
        None
    }
    /// Mémoire du circuit ajoutée à la suite de la RAM à pile.
    fn extra_save(&self) -> &[u8] {
        &[]
    }
}

pub struct Cart {
    pub board: Board,
    pub mapper: Box<dyn Mapper>,
}

impl Cart {
    #[inline]
    pub fn ppu_bus(&mut self, addr: u16) {
        if self.board.hooks.ppu_bus {
            self.mapper.ppu_bus(&mut self.board, addr);
        }
    }
    #[inline(always)]
    pub fn ppu_read(&mut self, addr: u16) -> u8 {
        if self.board.hooks.ppu_bus {
            self.mapper.ppu_bus(&mut self.board, addr);
        }
        if self.board.hooks.ppu_read {
            if let Some(v) = self.mapper.ppu_read(&mut self.board, addr) {
                return v;
            }
        }
        self.board.read_ppu(addr)
    }
    pub fn ppu_write(&mut self, addr: u16, v: u8) {
        self.ppu_bus(addr);
        self.board.write_ppu(addr, v);
    }
    #[inline(always)]
    pub fn cpu_read(&mut self, addr: u16) -> u8 {
        if self.board.hooks.cpu_read {
            if let Some(v) = self.mapper.read(&mut self.board, addr) {
                return v;
            }
        }
        if addr < 0x6000 { self.board.open_bus } else { self.board.read_prg(addr) }
    }
    pub fn cpu_write(&mut self, addr: u16, mut v: u8) {
        if addr >= 0x6000 {
            if addr >= 0x8000 && self.board.bus_conflicts {
                v &= self.board.read_prg(addr);
            }
            self.board.write_prg(addr, v);
        }
        self.mapper.write(&mut self.board, addr, v);
    }
}
