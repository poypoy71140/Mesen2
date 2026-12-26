//! Passe l'écran à 120 Hz pour les jeux américains et japonais, à 100 Hz pour les jeux
//! européens, le temps de la partie : chaque image du jeu reste alors affichée aussi
//! longtemps que les autres. Un écran sans 100 Hz reste à 120 Hz : à 60 ou 50 Hz, il
//! montrerait les images plus tard et les commandes sembleraient en retard.
//!
//! Le changement est provisoire (`CDS_FULLSCREEN`) : il n'est pas enregistré, et Windows
//! remet le mode habituel quand l'application se ferme, même après un plantage.

#[derive(Debug, PartialEq)]
pub enum Tuning {
    /// Rien à faire, l'écran convient.
    Fine,
    Switched(u32),
    Unavailable,
}

/// Choisit parmi les fréquences proposées par l'écran à la même définition.
/// `fps` : 60 ou 50 images par seconde.
fn choose(fps: u32, now: u32, offered: &[u32]) -> Tuning {
    // Windows annonce parfois 119 Hz pour 119,88.
    let multiple = |hz: u32| hz % fps == 0 || (hz + 1) % fps == 0;
    if now >= 2 * fps - 1 && multiple(now) {
        return Tuning::Fine;
    }
    match [2 * fps, 120].into_iter().find(|hz| *hz > now && offered.contains(hz)) {
        Some(hz) => Tuning::Switched(hz),
        // Descendre un peu, de 120 à 100 Hz, vaut le coup quand le rythme tombe juste.
        None if offered.contains(&(2 * fps)) => Tuning::Switched(2 * fps),
        None => Tuning::Unavailable,
    }
}

/// `(x, y)` : un point de l'écran où se trouve la fenêtre.
#[cfg(windows)]
pub fn tune(fps: u32, x: i32, y: i32) -> Tuning {
    use crate::journal::log;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::*;

    // SAFETY : structures C remises à zéro, avec leur taille remplie avant chaque appel.
    unsafe {
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) == 0 {
            log("Écran : introuvable, fréquence inchangée");
            return Tuning::Unavailable;
        }
        let device = info.szDevice.as_ptr();
        let read = |n: u32| {
            let mut m: DEVMODEW = zeroed();
            m.dmSize = size_of::<DEVMODEW>() as u16;
            (EnumDisplaySettingsW(device, n, &mut m) != 0).then_some(m)
        };
        let Some(now) = read(ENUM_CURRENT_SETTINGS) else {
            log("Écran : mode actuel illisible, fréquence inchangée");
            return Tuning::Unavailable;
        };
        let interlaced = |m: &DEVMODEW| m.Anonymous2.dmDisplayFlags & DM_INTERLACED != 0;
        let modes: Vec<DEVMODEW> = (0..)
            .map_while(read)
            .filter(|m| {
                (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel)
                    && !interlaced(m)
            })
            .collect();
        let mut offered: Vec<u32> = modes.iter().map(|m| m.dmDisplayFrequency).collect();
        offered.sort_unstable();
        offered.dedup();
        log(format!(
            "Écran : {} x {} à {} Hz, fréquences proposées à cette taille : {offered:?}",
            now.dmPelsWidth, now.dmPelsHeight, now.dmDisplayFrequency
        ));
        // Pour savoir si 100 Hz existe dans une autre définition, et avec quelle carte.
        let mut other: Vec<String> = (0..)
            .map_while(read)
            .filter(|m| m.dmDisplayFrequency == 100 && !interlaced(m))
            .map(|m| format!("{} x {}", m.dmPelsWidth, m.dmPelsHeight))
            .collect();
        other.dedup();
        let mut card: DISPLAY_DEVICEW = zeroed();
        card.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        let mut n = 0;
        while EnumDisplayDevicesW(null(), n, &mut card, 0) != 0 && card.DeviceName != info.szDevice {
            n += 1;
        }
        let end = card.DeviceString.iter().position(|c| *c == 0).unwrap_or(0);
        log(format!(
            "Carte graphique : {}, tailles proposées à 100 Hz : {}",
            String::from_utf16_lossy(&card.DeviceString[..end]),
            if other.is_empty() { "aucune".into() } else { other.join(", ") }
        ));
        loop {
            let hz = match choose(fps, now.dmDisplayFrequency, &offered) {
                Tuning::Switched(hz) => hz,
                other => return other,
            };
            // On garde le mode actuel, orientation et position comprises : seule la fréquence change.
            let mut mode = now;
            mode.dmDisplayFrequency = hz;
            mode.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
            let mut result = ChangeDisplaySettingsExW(device, &mode, null_mut(), CDS_FULLSCREEN | CDS_TEST, null());
            if result == DISP_CHANGE_SUCCESSFUL {
                result = ChangeDisplaySettingsExW(device, &mode, null_mut(), CDS_FULLSCREEN, null());
            }
            if result == DISP_CHANGE_SUCCESSFUL {
                let got = read(ENUM_CURRENT_SETTINGS).map_or(0, |m| m.dmDisplayFrequency);
                log(format!("Écran passé à {hz} Hz (Windows annonce {got} Hz)"));
                return Tuning::Switched(hz);
            }
            log(format!("Écran : passage à {hz} Hz refusé (code {result})"));
            offered.retain(|f| *f != hz);
        }
    }
}

/// Remet le mode habituel de tous les écrans.
#[cfg(windows)]
pub fn restore() {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Graphics::Gdi::*;
    // SAFETY : sans écran ni mode, Windows relit simplement ses réglages enregistrés.
    let result = unsafe { ChangeDisplaySettingsExW(null(), null(), null_mut(), 0, null()) };
    crate::journal::log(format!("Écran remis à sa fréquence habituelle (code {result})"));
}

#[cfg(not(windows))]
pub fn tune(fps: u32, _x: i32, _y: i32) -> Tuning {
    choose(fps, 0, &[])
}
#[cfg(not(windows))]
pub fn restore() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choix_de_la_frequence() {
        let tv = [24, 50, 59, 60, 100, 119, 120];
        assert_eq!(choose(50, 120, &tv), Tuning::Switched(100));
        assert_eq!(choose(50, 60, &tv), Tuning::Switched(100));
        assert_eq!(choose(60, 60, &tv), Tuning::Switched(120));
        assert_eq!(choose(60, 100, &tv), Tuning::Switched(120));
        // Sa télé : pas de 100 Hz en 4K, on reste à 120 Hz et on n'y descend jamais à 50.
        let no_100 = [50, 59, 60, 119, 120];
        assert_eq!(choose(50, 120, &no_100), Tuning::Unavailable);
        assert_eq!(choose(50, 60, &no_100), Tuning::Switched(120));
        assert_eq!(choose(60, 50, &no_100), Tuning::Switched(120));
        assert_eq!(choose(50, 60, &[50, 60]), Tuning::Unavailable);
        for (fps, now) in [(50, 100), (50, 200), (60, 119), (60, 120), (60, 240)] {
            assert_eq!(choose(fps, now, &tv), Tuning::Fine);
        }
        assert_eq!(choose(60, 60, &[60]), Tuning::Unavailable);
        assert_eq!(choose(50, 144, &[60, 144]), Tuning::Unavailable);
        // 0 ou 1 : fréquence par défaut, inconnue.
        assert_eq!(choose(60, 0, &[]), Tuning::Unavailable);
    }
}
