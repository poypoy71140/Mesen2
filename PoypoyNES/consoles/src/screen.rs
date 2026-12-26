//! Image, son et sauvegardes qui sortent d'un moteur.

use jgenesis_common::frontend::{
    AudioOutput, Color, ColorCorrection, FrameSize, FrameTiming, RenderFrameOptions, Renderer, SaveWriter,
};
use std::collections::BTreeMap;
use std::convert::Infallible;

/// Dernière image rendue par le moteur.
#[derive(Default)]
pub struct Screen {
    /// Points en 0xFFRRGGBB.
    pub pixels: Vec<u32>,
    pub size: (usize, usize),
    /// Largeur d'un point divisée par sa hauteur, sur une télé de l'époque.
    pub ratio: f32,
    pub fps: f64,
    /// Durée de cette image-là, en secondes : une Game Boy qui rallume son écran en fait de plus courtes.
    pub lasted: f64,
    raw: Vec<u32>,
    colors: Colors,
}
impl Renderer for Screen {
    type Err = Infallible;
    fn render_frame(
        &mut self,
        buffer: &[Color],
        size: FrameSize,
        timing: FrameTiming,
        options: RenderFrameOptions,
    ) -> Result<(), Infallible> {
        self.size = (size.width as usize, size.height as usize);
        self.ratio = options.pixel_aspect_ratio.map_or(1.0, f64::from) as f32;
        self.fps = timing.average_fps;
        self.lasted = timing.duration().as_secs_f64();
        self.colors.tune(options.color_correction);
        let new = buffer[..self.size.0 * self.size.1].iter().map(|c| self.colors.of(*c));
        self.pixels.clear();
        if options.frame_blending && self.raw.len() == self.size.0 * self.size.1 {
            // Un écran à cristaux liquides garde un peu de l'image d'avant : certains jeux
            // s'en servent pour leurs transparences.
            for (n, old) in new.zip(&mut self.raw) {
                self.pixels.push(0xFF00_0000 | ((n & 0xFE_FEFE) >> 1) + ((*old & 0xFE_FEFE) >> 1) + (n & *old & 0x01_0101));
                *old = n;
            }
        } else {
            self.raw.clear();
            self.raw.extend(new);
            self.pixels.extend_from_slice(&self.raw);
        }
        Ok(())
    }
}

/// Couleurs ternes des écrans de Game Boy Color et Advance, pour lesquelles les jeux étaient dessinés.
struct Colors {
    kind: ColorCorrection,
    /// Part de chaque couleur d'arrivée apportée par chaque couleur de départ.
    parts: Option<Box<[[[u16; 256]; 3]; 3]>>,
}
impl Default for Colors {
    fn default() -> Self {
        Colors { kind: ColorCorrection::None, parts: None }
    }
}
impl Colors {
    fn tune(&mut self, kind: ColorCorrection) {
        if kind == self.kind {
            return;
        }
        self.kind = kind;
        // Mélanges du domaine public, repris de libretro/common-shaders (gbc-color, gba-color).
        let (gamma, m): (f32, [[f32; 3]; 3]) = match kind {
            ColorCorrection::None => return self.parts = None,
            ColorCorrection::GbcLcd { screen_gamma } => {
                (screen_gamma.into(), [[0.78824, 0.12157, 0.0], [0.025, 0.72941, 0.275], [0.12039, 0.12157, 0.82]])
            }
            ColorCorrection::GbaLcd { screen_gamma } => {
                (screen_gamma.into(), [[0.845, 0.17, 0.015], [0.09, 0.68, 0.23], [0.16, 0.085, 0.755]])
            }
        };
        let part = |to: usize, from: usize, v: usize| {
            ((v as f32 / 255.0).powf(gamma / 2.2) * m[to][from] * 255.0 * 64.0).round() as u16
        };
        let table = std::array::from_fn(|to| std::array::from_fn(|from| std::array::from_fn(|v| part(to, from, v))));
        self.parts = Some(Box::new(table));
    }
    fn of(&self, c: Color) -> u32 {
        let [r, g, b] = match &self.parts {
            None => [c.r as u32, c.g as u32, c.b as u32],
            Some(p) => std::array::from_fn(|to| {
                let sum = p[to][0][c.r as usize] as u32 + p[to][1][c.g as usize] as u32 + p[to][2][c.b as usize] as u32;
                (sum >> 6).min(255)
            }),
        };
        0xFF00_0000 | r << 16 | g << 8 | b
    }
}

/// Échantillons gauche puis droite.
#[derive(Default)]
pub struct Sound(pub Vec<f32>);
impl AudioOutput for Sound {
    type Err = Infallible;
    fn push_sample(&mut self, l: f64, r: f64) -> Result<(), Infallible> {
        self.0.extend([l as f32, r as f32]);
        Ok(())
    }
}

/// Mémoires à pile, par nom : « sav » pour la principale.
pub type Saves = BTreeMap<String, Vec<u8>>;

#[derive(Default)]
pub struct Battery(pub Saves);
impl SaveWriter for Battery {
    type Err = String;
    fn load_bytes(&mut self, extension: &str) -> Result<Vec<u8>, String> {
        self.0.get(extension).cloned().ok_or_else(|| "absent".into())
    }
    fn persist_bytes(&mut self, extension: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.insert(extension.into(), bytes.to_vec());
        Ok(())
    }
    fn load_serialized<D: bincode::Decode<()>>(&mut self, extension: &str) -> Result<D, String> {
        let data = self.load_bytes(extension)?;
        bincode::decode_from_slice(&data, bincode::config::standard()).map(|d| d.0).map_err(|e| e.to_string())
    }
    fn persist_serialized<E: bincode::Encode>(&mut self, extension: &str, data: E) -> Result<(), String> {
        let v = bincode::encode_to_vec(data, bincode::config::standard()).map_err(|e| e.to_string())?;
        self.persist_bytes(extension, &v)
    }
}

/// Tout ce qui sort d'une console pendant une image.
#[derive(Default)]
pub struct Out {
    pub screen: Screen,
    pub sound: Sound,
    pub battery: Battery,
}
