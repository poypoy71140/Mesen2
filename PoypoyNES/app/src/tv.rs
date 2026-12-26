//! Passe l'écran à 120 Hz pour les jeux américains et japonais, à 100 Hz pour les jeux
//! européens, le temps de la partie : chaque image du jeu reste alors affichée aussi
//! longtemps que les autres. Un écran sans 100 Hz reste à 120 Hz : à 60 ou 50 Hz, il
//! montrerait les images plus tard et les commandes sembleraient en retard.
//!
//! Le changement est provisoire (`CDS_FULLSCREEN`) : il n'est pas enregistré, et Windows
//! remet le mode habituel quand l'application se ferme, même après un plantage.
//!
//! Une fréquence ajoutée à la main dans le panneau de la carte graphique peut manquer dans
//! la liste de Windows, qui cache les modes que l'écran n'annonce pas. On la demande quand
//! même, mais le joueur doit confirmer qu'il voit l'image, sinon l'ancienne revient.

#[derive(Debug, PartialEq)]
pub enum Tuning {
    /// Rien à faire, l'écran convient.
    Fine,
    Switched(u32),
    /// Mode caché par Windows, à faire confirmer.
    #[cfg_attr(not(any(windows, feature = "essai")), allow(dead_code))]
    Unsure(u32),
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
    let has = |hz: &u32| offered.contains(hz);
    // Descendre un peu, de 120 à 100 Hz, vaut le coup quand le rythme tombe juste.
    let exact = [2 * fps, 2 * fps - 1].into_iter().find(has);
    match exact.or(Some(120).filter(|hz| *hz > now && has(hz))) {
        Some(hz) => Tuning::Switched(hz),
        None => Tuning::Unavailable,
    }
}

/// `(x, y)` : un point de l'écran où se trouve la fenêtre.
/// `hidden` : essayer aussi un mode caché par Windows.
#[cfg(windows)]
pub fn tune(fps: u32, x: i32, y: i32, hidden: bool) -> Tuning {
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
        let read_as = |n: u32, flags: u32| {
            let mut m: DEVMODEW = zeroed();
            m.dmSize = size_of::<DEVMODEW>() as u16;
            (EnumDisplaySettingsExW(device, n, &mut m, flags) != 0).then_some(m)
        };
        let read = |n: u32| read_as(n, 0);
        let Some(now) = read(ENUM_CURRENT_SETTINGS) else {
            log("Écran : mode actuel illisible, fréquence inchangée");
            return Tuning::Unavailable;
        };
        let interlaced = |m: &DEVMODEW| m.Anonymous2.dmDisplayFlags & DM_INTERLACED != 0;
        let same_size = |m: &DEVMODEW| {
            (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel)
        };
        let list = |flags: u32| {
            let all = (0..).map_while(|n| read_as(n, flags)).filter(|m| same_size(m) && !interlaced(m));
            let mut v: Vec<u32> = all.map(|m| m.dmDisplayFrequency).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let mut offered = list(0);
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
        // On garde le mode actuel, orientation et position comprises : seule la fréquence change.
        let change = |hz: u32| {
            let mut mode = now;
            mode.dmDisplayFrequency = hz;
            mode.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
            let test = ChangeDisplaySettingsExW(device, &mode, null_mut(), CDS_FULLSCREEN | CDS_TEST, null());
            if test != DISP_CHANGE_SUCCESSFUL {
                return test;
            }
            ChangeDisplaySettingsExW(device, &mode, null_mut(), CDS_FULLSCREEN, null())
        };
        let current = || read(ENUM_CURRENT_SETTINGS).map_or(0, |m| m.dmDisplayFrequency);

        let ideal = 2 * fps;
        let near = |hz: u32| hz == ideal || hz + 1 == ideal;
        if hidden && choose(fps, now.dmDisplayFrequency, &offered) != Tuning::Fine && !offered.iter().any(|hz| near(*hz)) {
            let raw = list(EDS_RAWMODE);
            log(format!("Écran : fréquences connues de la carte à cette taille : {raw:?}"));
            let hz = raw.into_iter().rev().find(|hz| near(*hz)).unwrap_or(ideal);
            let first = change(hz);
            let second = if first == DISP_CHANGE_SUCCESSFUL { None } else { Some(change_target(&info.szDevice, hz)) };
            let got = current();
            log(format!("Écran : {hz} Hz demandé quand même, codes {first} et {second:?}, Windows annonce {got} Hz"));
            if near(got) {
                return Tuning::Unsure(got);
            }
            if first == DISP_CHANGE_SUCCESSFUL || second == Some(0) {
                restore();
            }
        }
        loop {
            let hz = match choose(fps, now.dmDisplayFrequency, &offered) {
                Tuning::Switched(hz) => hz,
                other => return other,
            };
            let result = change(hz);
            if result == DISP_CHANGE_SUCCESSFUL {
                let got = current();
                log(format!("Écran passé à {hz} Hz (Windows annonce {got} Hz)"));
                return Tuning::Switched(hz);
            }
            log(format!("Écran : passage à {hz} Hz refusé (code {result})"));
            offered.retain(|f| *f != hz);
        }
    }
}

/// Vrai si la fréquence a été changée par `change_target`, que Windows n'annule pas tout seul.
#[cfg(windows)]
static BY_TARGET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Demande la fréquence à la sortie vidéo elle-même, sans l'enregistrer. Windows vérifie
/// d'abord que la carte l'accepte. Rend 0 si c'est fait.
#[cfg(windows)]
unsafe fn change_target(device: &[u16; 32], hz: u32) -> i32 {
    use std::mem::{size_of, zeroed};
    use std::ptr::null_mut;
    use windows_sys::Win32::Devices::Display::*;

    let (mut np, mut nm) = (0, 0);
    let code = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm);
    if code != 0 {
        return code as i32;
    }
    let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![zeroed(); np as usize];
    let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![zeroed(); nm as usize];
    let code =
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), null_mut());
    if code != 0 {
        return code as i32;
    }
    paths.truncate(np as usize);
    let ours = paths.iter_mut().find(|p| {
        let mut name: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
        name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        name.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
        name.header.adapterId = p.sourceInfo.adapterId;
        name.header.id = p.sourceInfo.id;
        DisplayConfigGetDeviceInfo(&mut name.header) == 0 && name.viewGdiDeviceName == *device
    });
    let Some(path) = ours else { return -1 };
    path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: hz, Denominator: 1 };
    // Sans détail du signal : Windows prend celui qui correspond à cette fréquence.
    path.targetInfo.Anonymous.modeInfoIdx = u32::MAX;
    for flag in [SDC_VALIDATE, SDC_APPLY] {
        let code = SetDisplayConfig(np, paths.as_ptr(), nm, modes.as_ptr(), flag | SDC_USE_SUPPLIED_DISPLAY_CONFIG);
        if code != 0 {
            return code;
        }
    }
    BY_TARGET.store(true, std::sync::atomic::Ordering::Relaxed);
    0
}

/// Remet le mode habituel de tous les écrans.
#[cfg(windows)]
pub fn restore() {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Devices::Display::{SetDisplayConfig, SDC_APPLY, SDC_USE_DATABASE_CURRENT};
    use windows_sys::Win32::Graphics::Gdi::*;
    // SAFETY : sans écran ni mode, Windows relit simplement ses réglages enregistrés.
    let result = unsafe {
        if BY_TARGET.swap(false, std::sync::atomic::Ordering::Relaxed) {
            SetDisplayConfig(0, null(), 0, null(), SDC_APPLY | SDC_USE_DATABASE_CURRENT);
        }
        ChangeDisplaySettingsExW(null(), null(), null_mut(), 0, null())
    };
    crate::journal::log(format!("Écran remis à sa fréquence habituelle (code {result})"));
}

#[cfg(not(windows))]
pub fn tune(fps: u32, _x: i32, _y: i32, _hidden: bool) -> Tuning {
    #[cfg(feature = "essai")]
    if _hidden {
        return Tuning::Unsure(2 * fps);
    }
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
        assert_eq!(choose(50, 120, &[60, 99, 120]), Tuning::Switched(99));
        // 0 ou 1 : fréquence par défaut, inconnue.
        assert_eq!(choose(60, 0, &[]), Tuning::Unavailable);
    }
}
