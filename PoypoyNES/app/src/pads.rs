//! Affichage des manettes, avec les mêmes images que 1 Up Controllers : chaque bouton
//! enfoncé s'allume à sa place.

use crate::gfx::{fit, Gfx, Picture, LIT, R};
use crate::lang::t;
use std::collections::HashMap;

/// Boutons selon leur place : le A de Nintendo est à l'est, celui de Xbox au sud.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    East,
    South,
    North,
    West,
    Select,
    Start,
    Home,
    L,
    R,
    /// Clic des sticks.
    StickL,
    StickR,
    L2,
    R2,
    LUp,
    LDown,
    LLeft,
    LRight,
    RUp,
    RDown,
    RLeft,
    RRight,
}
impl Key {
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
    /// Nom utilisé dans le fichier de réglages.
    pub fn from_name(s: &str) -> Option<Key> {
        KEYS.into_iter().find(|k| format!("{k:?}") == s)
    }
}
pub const KEYS: [Key; 25] = [
    Key::Up, Key::Down, Key::Left, Key::Right, Key::East, Key::South, Key::North, Key::West, Key::Select, Key::Start,
    Key::Home, Key::L, Key::R, Key::L2, Key::R2, Key::StickL, Key::StickR, Key::LUp, Key::LDown, Key::LLeft, Key::LRight,
    Key::RUp, Key::RDown, Key::RLeft, Key::RRight,
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Model {
    Nes,
    NesUsb,
    Famicom1,
    Famicom2,
    Snes,
    Nes30,
    Sn30,
    Sn30Pro,
    SwitchPro,
    Xbox,
    Ps4,
    Ps5,
}

/// Place d'un bouton sur l'image, large de 700 : rond, ou rectangle arrondi.
#[derive(Clone, Copy)]
enum Spot {
    O(f32, f32, f32),
    B(f32, f32, f32, f32),
}
use Spot::{B, O};

struct Info {
    key: &'static str,
    name: &'static str,
    image: &'static [u8],
    spots: &'static [(Key, Spot)],
}

/// Croix : quatre branches autour du centre, de longueur `$l` et de largeur `$w`.
macro_rules! cross {
    ($x:expr, $y:expr, $l:expr, $w:expr $(, $k:expr => $s:expr)* $(,)?) => {
        &[
            (Key::Up, B($x - $w / 2.0, $y - $l, $w, $l - $w / 2.0)),
            (Key::Down, B($x - $w / 2.0, $y + $w / 2.0, $w, $l - $w / 2.0)),
            (Key::Left, B($x - $l, $y - $w / 2.0, $l - $w / 2.0, $w)),
            (Key::Right, B($x + $w / 2.0, $y - $w / 2.0, $l - $w / 2.0, $w)),
            $(($k, $s)),*
        ]
    };
}
macro_rules! image {
    ($n:expr) => {
        include_bytes!(concat!("../assets/manettes/", $n, ".webp"))
    };
}

const MODELS: [Model; 12] = [
    Model::Nes, Model::NesUsb, Model::Famicom1, Model::Famicom2, Model::Snes, Model::Nes30, Model::Sn30, Model::Sn30Pro,
    Model::SwitchPro, Model::Xbox, Model::Ps4, Model::Ps5,
];

#[rustfmt::skip]
fn info(m: Model) -> Info {
    let i = |key, name, image, spots| Info { key, name, image, spots };
    match m {
        Model::Nes => i("nes", "NES", image!("nes"), cross!(122.0, 178.0, 64.0, 46.0,
            Key::East => O(583.0, 213.0, 33.0), Key::South => O(491.0, 213.0, 33.0),
            Key::Select => B(249.0, 201.0, 58.0, 24.0), Key::Start => B(339.0, 201.0, 58.0, 24.0))),
        Model::NesUsb => i("nesusb", "NES USB", image!("nesusb"), cross!(123.0, 176.0, 64.0, 46.0,
            Key::East => O(587.0, 212.0, 33.0), Key::South => O(496.0, 212.0, 33.0),
            Key::Select => B(252.0, 199.0, 58.0, 24.0), Key::Start => B(344.0, 199.0, 58.0, 24.0))),
        Model::Famicom1 => i("famicom1", "Famicom I", image!("famicom1"), cross!(112.0, 173.0, 66.0, 48.0,
            Key::East => O(593.0, 207.0, 32.0), Key::South => O(499.0, 207.0, 32.0),
            Key::Select => B(242.0, 195.0, 58.0, 24.0), Key::Start => B(336.0, 195.0, 58.0, 24.0))),
        Model::Famicom2 => i("famicom2", "Famicom II", image!("famicom2"), cross!(112.0, 173.0, 66.0, 48.0,
            Key::East => O(593.0, 207.0, 32.0), Key::South => O(499.0, 207.0, 32.0))),
        Model::Snes => i("snes", "Super Nintendo", image!("snes"), cross!(145.0, 145.0, 56.0, 38.0,
            Key::East => O(592.0, 138.0, 27.0), Key::South => O(524.0, 190.0, 27.0),
            Key::North => O(529.0, 89.0, 27.0), Key::West => O(460.0, 140.0, 27.0),
            Key::Select => O(272.0, 165.0, 20.0), Key::Start => O(344.0, 164.0, 20.0),
            Key::L => B(90.0, 8.0, 120.0, 12.0), Key::R => B(490.0, 8.0, 120.0, 12.0))),
        Model::Nes30 => i("nes30", "8BitDo NES30", image!("nes30"), cross!(120.0, 175.0, 64.0, 46.0,
            Key::East => O(610.0, 150.0, 33.0), Key::South => O(545.0, 217.0, 33.0),
            Key::North => O(545.0, 83.0, 33.0), Key::West => O(478.0, 150.0, 33.0),
            Key::Select => B(251.0, 197.0, 58.0, 24.0), Key::Start => B(341.0, 197.0, 58.0, 24.0),
            Key::L => B(20.0, 6.0, 110.0, 14.0), Key::R => B(570.0, 6.0, 110.0, 14.0))),
        Model::Sn30 => i("sn30classic", "8BitDo SN30", image!("sn30classic"), cross!(129.0, 157.0, 66.0, 50.0,
            Key::East => O(621.0, 158.0, 29.0), Key::South => O(552.0, 209.0, 29.0),
            Key::North => O(552.0, 106.0, 29.0), Key::West => O(483.0, 158.0, 29.0),
            Key::Select => B(258.0, 167.0, 62.0, 22.0), Key::Start => B(331.0, 167.0, 62.0, 22.0),
            Key::L => B(84.0, 2.0, 138.0, 14.0), Key::R => B(476.0, 2.0, 138.0, 14.0))),
        Model::Sn30Pro => i("sn30", "8BitDo SN30 Pro", image!("sn30pro"), cross!(141.0, 114.0, 62.0, 44.0,
            Key::East => O(628.0, 115.0, 27.0), Key::South => O(562.0, 167.0, 27.0),
            Key::North => O(561.0, 63.0, 27.0), Key::West => O(495.0, 115.0, 27.0),
            Key::Select => B(273.0, 101.0, 58.0, 22.0), Key::Start => B(343.0, 101.0, 58.0, 22.0),
            Key::Home => O(561.0, 239.0, 21.0), Key::StickL => O(246.0, 215.0, 40.0), Key::StickR => O(459.0, 215.0, 40.0),
            Key::L => B(84.0, 1.0, 138.0, 13.0), Key::R => B(476.0, 1.0, 138.0, 13.0))),
        Model::SwitchPro => i("switchpro", "Switch Pro", image!("switchpro"), cross!(226.0, 197.0, 52.0, 34.0,
            Key::East => O(571.0, 110.0, 24.0), Key::South => O(515.0, 150.0, 24.0),
            Key::North => O(520.0, 72.0, 24.0), Key::West => O(464.0, 111.0, 24.0),
            Key::Select => O(264.0, 71.0, 16.0), Key::Start => O(428.0, 69.0, 16.0),
            Key::Home => O(386.0, 113.0, 17.0), Key::StickL => O(156.0, 108.0, 38.0), Key::StickR => O(417.0, 182.0, 38.0),
            Key::L => B(130.0, 26.0, 120.0, 13.0), Key::R => B(450.0, 26.0, 120.0, 13.0))),
        Model::Xbox => i("xbox", "Xbox", image!("xbox"), cross!(250.0, 273.0, 48.0, 38.0,
            Key::East => O(583.0, 140.0, 26.0), Key::South => O(534.0, 189.0, 26.0),
            Key::North => O(534.0, 90.0, 26.0), Key::West => O(485.0, 140.0, 26.0),
            Key::Select => O(301.0, 140.0, 15.0), Key::Start => O(399.0, 140.0, 15.0),
            Key::Home => O(350.0, 61.0, 24.0), Key::StickL => O(164.0, 137.0, 38.0), Key::StickR => O(448.0, 273.0, 38.0),
            Key::L => B(130.0, 26.0, 130.0, 14.0), Key::R => B(440.0, 26.0, 130.0, 14.0))),
        Model::Ps4 => i("ps4", "PlayStation 4", image!("ps4"), &[
            (Key::Up, O(163.0, 78.0, 19.0)), (Key::Down, O(140.0, 137.0, 19.0)), (Key::Left, O(121.0, 97.0, 19.0)),
            (Key::Right, O(180.0, 111.0, 19.0)), (Key::East, O(607.0, 145.0, 24.0)), (Key::South, O(546.0, 187.0, 24.0)),
            (Key::North, O(568.0, 95.0, 24.0)), (Key::West, O(508.0, 137.0, 24.0)), (Key::Select, O(235.0, 60.0, 14.0)),
            (Key::Start, O(503.0, 80.0, 14.0)), (Key::Home, O(333.0, 225.0, 17.0)), (Key::StickL, O(217.0, 187.0, 36.0)),
            (Key::StickR, O(428.0, 208.0, 36.0)), (Key::L, B(150.0, 24.0, 60.0, 13.0)), (Key::R, B(560.0, 52.0, 60.0, 13.0))]),
        Model::Ps5 => i("ps5", "PlayStation 5", image!("ps5"), &[
            (Key::Up, O(157.0, 89.0, 18.0)), (Key::Down, O(161.0, 156.0, 18.0)), (Key::Left, O(124.0, 124.0, 18.0)),
            (Key::Right, O(194.0, 121.0, 18.0)), (Key::East, O(608.0, 124.0, 21.0)), (Key::South, O(563.0, 167.0, 21.0)),
            (Key::North, O(558.0, 79.0, 21.0)), (Key::West, O(514.0, 124.0, 21.0)), (Key::Select, O(207.0, 57.0, 13.0)),
            (Key::Start, O(507.0, 57.0, 13.0)), (Key::Home, O(363.0, 207.0, 20.0)), (Key::StickL, O(261.0, 192.0, 36.0)),
            (Key::StickR, O(471.0, 192.0, 36.0)), (Key::L, B(130.0, 30.0, 70.0, 12.0)), (Key::R, B(520.0, 30.0, 70.0, 12.0))]),
    }
}

impl Model {
    pub fn key(self) -> &'static str {
        info(self).key
    }
    pub fn name(self) -> &'static str {
        info(self).name
    }
    pub fn from_key(k: &str) -> Option<Model> {
        MODELS.into_iter().find(|m| m.key() == k)
    }
    pub fn next(self) -> Model {
        let i = MODELS.iter().position(|m| *m == self).unwrap_or(0);
        MODELS[(i + 1) % MODELS.len()]
    }
    pub fn has_sticks(self) -> bool {
        self.shows(Key::StickL)
    }
    pub fn shows(self, k: Key) -> bool {
        info(self).spots.iter().any(|s| s.0 == k)
    }

    /// Devine l'image d'après le nom de la manette et son identifiant USB ou Bluetooth.
    pub fn guess(name: &str, guid: &str, axes: u32) -> Model {
        let n = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        // Le GUID de SDL contient le fabricant et le modèle, octets inversés.
        let word = |i: usize| guid.get(i..i + 4).map(|s| format!("{}{}", &s[2..], &s[..2])).unwrap_or_default();
        let (vendor, product) = (word(8), word(16));
        if has(&["hvc controller", "family computer", "famicom"]) && !has(&["super"]) {
            return if has(&["(2)", "(ii)"]) { Model::Famicom2 } else { Model::Famicom1 };
        }
        if has(&["sn30 pro", "sf30 pro", "sn30pro"]) {
            return Model::Sn30Pro;
        }
        if has(&["nes30", "fc30", "n30"]) && !has(&["sn30"]) {
            return Model::Nes30;
        }
        if has(&["sn30", "sf30", "snes30", "sfc30"]) {
            return Model::Sn30;
        }
        if has(&["snes", "super nes", "super nintendo", "super famicom"]) || (vendor == "057e" && product == "2017") {
            return Model::Snes;
        }
        if has(&["nes controller"]) {
            return Model::Nes;
        }
        match (vendor.as_str(), product.as_str()) {
            ("057e", "2009") => Model::SwitchPro,
            ("054c", "0ce6" | "0df2") => Model::Ps5,
            ("054c", _) => Model::Ps4,
            ("081f", "e401") => Model::Snes,
            ("0079", "0011") => Model::NesUsb,
            ("045e", _) => Model::Xbox,
            _ if has(&["xbox", "xinput", "x-box"]) => Model::Xbox,
            _ if has(&["dualsense"]) => Model::Ps5,
            _ if has(&["dualshock", "playstation"]) => Model::Ps4,
            _ if axes >= 4 => Model::Xbox,
            _ => Model::NesUsb,
        }
    }

    /// A à droite et B en bas, comme chez Nintendo ; sinon comme sur une Xbox.
    pub fn nintendo(self) -> bool {
        !matches!(self, Model::Xbox | Model::Ps4 | Model::Ps5)
    }
    /// Nom écrit sur le bouton.
    pub fn label(self, k: Key) -> &'static str {
        let nintendo = self.nintendo();
        let ps = matches!(self, Model::Ps4 | Model::Ps5);
        match k {
            Key::Up => t("Haut", "Up"),
            Key::Down => t("Bas", "Down"),
            Key::Left => t("Gauche", "Left"),
            Key::Right => t("Droite", "Right"),
            Key::East if ps => t("Rond", "Circle"),
            Key::South if ps => t("Croix", "Cross"),
            Key::North if ps => "Triangle",
            Key::West if ps => t("Carré", "Square"),
            Key::East => if nintendo { "A" } else { "B" },
            Key::South => if nintendo { "B" } else { "A" },
            Key::North => if nintendo { "X" } else { "Y" },
            Key::West => if nintendo { "Y" } else { "X" },
            Key::Select => "Select",
            Key::Start => "Start",
            Key::Home => "Home",
            Key::L if ps => "L1",
            Key::R if ps => "R1",
            Key::L => "L",
            Key::R => "R",
            Key::L2 => "L2",
            Key::R2 => "R2",
            Key::StickL => t("Clic stick gauche", "Left stick click"),
            Key::StickR => t("Clic stick droit", "Right stick click"),
            Key::LUp => t("Stick gauche haut", "Left stick up"),
            Key::LDown => t("Stick gauche bas", "Left stick down"),
            Key::LLeft => t("Stick gauche gauche", "Left stick left"),
            Key::LRight => t("Stick gauche droite", "Left stick right"),
            Key::RUp => t("Stick droit haut", "Right stick up"),
            Key::RDown => t("Stick droit bas", "Right stick down"),
            Key::RLeft => t("Stick droit gauche", "Right stick left"),
            Key::RRight => t("Stick droit droite", "Right stick right"),
        }
    }
    /// « A + Droite », ou rien.
    pub fn pressed(self, lit: u32) -> String {
        let on: Vec<&str> = KEYS.iter().filter(|k| lit & k.bit() != 0).map(|k| self.label(*k)).collect();
        on.join(" + ")
    }
}

/// Images des manettes, décodées à la première utilisation.
#[derive(Default)]
pub struct Images(HashMap<Model, Option<Picture>>);

impl Images {
    pub fn lost(&mut self) {
        self.0.clear();
    }
    /// Dessine la manette dans la zone, boutons enfoncés allumés. Rend la place occupée.
    pub fn draw(&mut self, g: &mut Gfx, m: Model, lit: u32, area: R) -> R {
        let d = info(m);
        let pic = self.0.entry(m).or_insert_with(|| {
            let i = image::load_from_memory(d.image).ok()?.to_rgba8();
            let small = image::imageops::thumbnail(&i, i.width() / 4, i.height() / 4);
            Some(Picture {
                tex: g.texture(i.width(), i.height(), &i, true)?,
                small: g.texture(small.width(), small.height(), &small, true),
                w: i.width() as f32,
                h: i.height() as f32,
            })
        });
        let Some(p) = pic else { return area };
        let r = fit(area, p.w, p.h);
        let tex = if r.w < 200.0 { p.small.as_ref().unwrap_or(&p.tex) } else { &p.tex };
        g.image(tex, r);
        let s = r.w / 700.0;
        for (key, spot) in d.spots {
            let on = |k: Key| lit & k.bit() != 0;
            match *spot {
                O(x, y, radius) => {
                    if on(*key) {
                        g.circle(r.x + x * s, r.y + y * s, radius * s, LIT);
                    }
                    // Stick penché : une pastille du côté où il va.
                    let tilt = match key {
                        Key::StickL => [Key::LUp, Key::LDown, Key::LLeft, Key::LRight],
                        Key::StickR => [Key::RUp, Key::RDown, Key::RLeft, Key::RRight],
                        _ => continue,
                    };
                    let side = |a: usize, b: usize| on(tilt[b]) as i32 as f32 - on(tilt[a]) as i32 as f32;
                    let (dx, dy) = (side(2, 3), side(0, 1));
                    if dx != 0.0 || dy != 0.0 {
                        let (x, y) = (x + dx * radius * 0.6, y + dy * radius * 0.6);
                        g.circle(r.x + x * s, r.y + y * s, radius * 0.5 * s, LIT);
                    }
                }
                B(x, y, w, h) => {
                    let mut light = |y: f32| g.round(R::new(r.x + x * s, r.y + y * s, w * s, h * s), 6.0 * s, LIT);
                    if on(*key) {
                        light(y);
                    }
                    // L2 et R2 sont derrière L et R : allumés juste au-dessus.
                    if (*key == Key::L && on(Key::L2)) || (*key == Key::R && on(Key::R2)) {
                        light(y - h * 1.3);
                    }
                }
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_lisibles() {
        assert!(KEYS.iter().enumerate().all(|(i, k)| !KEYS[..i].contains(k)));
        for m in MODELS {
            let i = image::load_from_memory(info(m).image).unwrap();
            assert_eq!(i.width(), 700, "{m:?}");
            assert_eq!(Model::from_key(m.key()), Some(m));
        }
    }
    #[test]
    fn modele_devine() {
        let g = |n: &str| Model::guess(n, "", 0);
        assert_eq!(g("Nintendo NES Controller (L)"), Model::Nes);
        assert_eq!(g("Nintendo HVC Controller (2)"), Model::Famicom2);
        assert_eq!(g("Nintendo Family Computer Controller (I)"), Model::Famicom1);
        assert_eq!(g("Nintendo SNES Controller"), Model::Snes);
        assert_eq!(g("8BitDo SN30 Pro"), Model::Sn30Pro);
        assert_eq!(g("8BitDo NES30"), Model::Nes30);
        assert_eq!(Model::guess("Wireless Controller", "030000004c050000e60c000011010000", 6), Model::Ps5);
        assert_eq!(Model::guess("USB Gamepad", "03000000790000001100000010010000", 2), Model::NesUsb);
    }
}
