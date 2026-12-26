//! Fausses manettes, pour essayer l'application sans matériel : `--features essai`.
//! Le fichier `faux.txt` de la configuration tient une manette par ligne :
//! `nom;fabricant;produit;connue (0 ou 1);boutons enfoncés (hexadécimal)`.
//! Bits 0 à 14 : boutons ; 16 à 23 : sticks gauche puis droit (haut, bas, gauche, droite) ;
//! 24 et 25 : gâchettes.
//! Il est relu à chaque image ; ajouter ou retirer une ligne branche ou débranche.

use sdl2::sys::*;
use std::ffi::CString;
use std::path::PathBuf;

const BUTTONS: u16 = 15;

pub struct Fake {
    file: PathBuf,
    ids: Vec<SDL_JoystickID>,
    /// Comme sur une vraie manette Switch, les gâchettes ne disent leur repos qu'au premier appui.
    touched: bool,
}

impl Fake {
    pub fn new(file: PathBuf) -> Self {
        Fake { file, ids: Vec::new(), touched: false }
    }
    pub fn tick(&mut self) {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split(';').collect()).filter(|v: &Vec<_>| v.len() == 5).collect();
        let hex = |s: &str| u32::from_str_radix(s, 16).unwrap_or(0);
        // SAFETY : SDL est ouvert, et les identifiants viennent de lui.
        unsafe {
            while self.ids.len() > lines.len() {
                let id = self.ids.pop().unwrap_or(-1);
                if let Some(i) = (0..SDL_NumJoysticks()).find(|i| SDL_JoystickGetDeviceInstanceID(*i) == id) {
                    SDL_JoystickDetachVirtual(i);
                }
            }
            for l in &lines[self.ids.len()..] {
                let name = CString::new(l[0]).unwrap_or_default();
                let mut d: SDL_VirtualJoystickDesc = std::mem::zeroed();
                d.version = 1;
                d.type_ = (l[3] == "1") as u16;
                d.nbuttons = BUTTONS;
                d.naxes = 6;
                d.axis_mask = 0x3F;
                d.vendor_id = hex(l[1]) as u16;
                d.product_id = hex(l[2]) as u16;
                d.button_mask = 0x7FFF;
                d.name = name.as_ptr();
                let i = SDL_JoystickAttachVirtualEx(&d);
                self.ids.push(SDL_JoystickGetDeviceInstanceID(i));
            }
            for (l, id) in lines.iter().zip(&self.ids) {
                let joy = SDL_JoystickFromInstanceID(*id);
                if !joy.is_null() {
                    self.touched |= hex(l[4]) != 0;
                    let on = |bit: u32| (hex(l[4]) >> bit & 1) as i32;
                    for (axis, minus, plus) in [(1, 16, 17), (0, 18, 19), (3, 20, 21), (2, 22, 23)] {
                        SDL_JoystickSetVirtualAxis(joy, axis, ((on(plus) - on(minus)) * 30_000) as i16);
                    }
                    for axis in [4, 5].into_iter().filter(|_| self.touched) {
                        let v = if on(20 + axis as u32) != 0 { i16::MAX } else { i16::MIN };
                        SDL_JoystickSetVirtualAxis(joy, axis, v);
                    }
                    for b in 0..BUTTONS as i32 {
                        SDL_JoystickSetVirtualButton(joy, b, (hex(l[4]) >> b & 1) as u8);
                    }
                }
            }
        }
    }
}
