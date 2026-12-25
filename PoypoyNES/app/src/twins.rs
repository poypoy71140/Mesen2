//! Manettes comptées deux fois. Des logiciels comme 1 Up Controllers, DS4Windows ou x360ce
//! créent une manette Xbox 360 virtuelle qui recopie la vraie : PoypoyNES verrait les deux.
//!
//! La copie est mise de côté quand Windows dit qu'elle est virtuelle et que la vraie est là,
//! ou quand elle appuie toujours en même temps qu'une autre. Si elle appuie toute seule,
//! c'est la manette d'un autre joueur : elle revient aussitôt.

use std::time::{Duration, Instant};

/// Retard possible entre la vraie manette et sa copie.
const DELAY: Duration = Duration::from_millis(120);
/// Appuis simultanés de suite avant de conclure à une copie, sans l'avis de Windows.
const PROOF: u32 = 6;

/// Manettes Xbox 360 vues par Windows.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Census {
    pub simulated: usize,
    pub real: usize,
}

/// Une manette à un instant donné.
#[derive(Clone, Copy)]
pub struct View {
    pub id: u32,
    /// Se présente comme une Xbox 360 : la seule forme que prennent les copies.
    pub x360: bool,
    /// Porte le numéro que 1 Up Controllers donne à ses copies : virtuelle à coup sûr.
    pub signed: bool,
    /// Boutons enfoncés, un bit chacun.
    pub down: u64,
}

struct Seen {
    id: u32,
    down: u64,
    pressed: Option<Instant>,
    /// Appuis dont on cherche encore l'équivalent sur une autre manette.
    waiting: Vec<Instant>,
    together: u32,
    alone: bool,
}

#[derive(Default)]
pub struct Twins {
    seen: Vec<Seen>,
}

impl Twins {
    /// Rend les manettes à mettre de côté.
    pub fn update(&mut self, now: Instant, views: &[View], census: Option<Census>) -> Vec<u32> {
        self.seen.retain(|s| views.iter().any(|v| v.id == s.id));
        for v in views {
            let i = self.seen.iter().position(|s| s.id == v.id).unwrap_or_else(|| {
                // Un bouton déjà tenu au branchement n'est pas un appui.
                self.seen.push(Seen { id: v.id, down: v.down, pressed: None, waiting: Vec::new(), together: 0, alone: false });
                self.seen.len() - 1
            });
            let s = &mut self.seen[i];
            if v.down & !s.down != 0 {
                s.pressed = Some(now);
                if v.x360 {
                    s.waiting.push(now);
                }
            }
            s.down = v.down;
        }

        // Les autres manettes : dernier appui, et bouton tenu en ce moment.
        let others: Vec<(Option<Instant>, bool)> = views
            .iter()
            .filter(|v| !v.x360)
            .filter_map(|v| self.seen.iter().find(|s| s.id == v.id))
            .map(|s| (s.pressed, s.down != 0))
            .collect();
        for s in &mut self.seen {
            let (mut together, mut alone) = (s.together, s.alone);
            s.waiting.retain(|at| {
                let near = |t: Instant| t.max(*at) - t.min(*at) <= DELAY;
                if others.iter().any(|o| o.0.is_some_and(near)) {
                    together += 1;
                    alone &= together < PROOF;
                    return false;
                }
                if now - *at <= DELAY {
                    return true;
                }
                // Un bouton tenu ailleurs ne prouve rien : les deux ont pu se croiser.
                if !others.iter().any(|o| o.1) {
                    (together, alone) = (0, true);
                }
                false
            });
            (s.together, s.alone) = (together, alone);
        }

        let suspects: Vec<u32> = views.iter().filter(|v| v.x360).map(|v| v.id).collect();
        let simulated = census.is_some_and(|c| c.simulated > 0 && c.real == 0);
        let never = census.is_some_and(|c| c.simulated == 0);
        let presumed = simulated && others.len() >= suspects.len();
        let signed = |id: u32| views.iter().any(|v| v.id == id && v.signed);
        let copy = |id: &u32| {
            let presumed = presumed || (signed(*id) && others.len() >= suspects.len());
            let never = never && !signed(*id);
            let s = self.seen.iter().find(|s| s.id == *id);
            s.is_some_and(|s| !never && !others.is_empty() && !s.alone && (presumed || s.together >= PROOF))
        };
        suspects.iter().copied().filter(copy).collect()
    }
}

/// Compte les manettes Xbox 360 branchées, et parmi elles celles du pilote ViGEmBus.
#[cfg(windows)]
pub fn census() -> Option<Census> {
    use std::ptr::null_mut;
    #[link(name = "cfgmgr32")]
    extern "system" {
        fn CM_Get_Device_ID_List_SizeW(len: *mut u32, filter: *const u16, flags: u32) -> u32;
        fn CM_Get_Device_ID_ListW(filter: *const u16, buffer: *mut u16, len: u32, flags: u32) -> u32;
        fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, flags: u32) -> u32;
        fn CM_Get_Parent(parent: *mut u32, node: u32, flags: u32) -> u32;
        fn CM_Get_Device_IDW(node: u32, buffer: *mut u16, len: u32, flags: u32) -> u32;
        fn CM_Get_DevNode_Registry_PropertyW(
            node: u32,
            property: u32,
            kind: *mut u32,
            buffer: *mut u16,
            bytes: *mut u32,
            flags: u32,
        ) -> u32;
    }
    const USB_PRESENT: u32 = 0x1 | 0x100; // par famille, seulement ce qui est branché
    const SERVICE: u32 = 5;
    const TEXT: usize = 260;
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let text = |b: &[u16]| String::from_utf16_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).to_uppercase();

    let usb = wide("USB");
    let mut len = 0;
    // SAFETY : tailles et tampons sont ceux que ces fonctions de Windows demandent.
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut len, usb.as_ptr(), USB_PRESENT) != 0 {
            return None;
        }
        let mut list = vec![0u16; len as usize + 1];
        if CM_Get_Device_ID_ListW(usb.as_ptr(), list.as_mut_ptr(), len, USB_PRESENT) != 0 {
            return None;
        }
        let mut found = Census::default();
        // 028E : une Xbox 360 ; 028F : le numéro que 1 Up Controllers donne à ses copies.
        let x360 = |s: &String| ["28E", "28F"].iter().any(|n| s.starts_with(&format!("USB\\VID_045E&PID_0{n}\\")));
        for id in list.split(|c| *c == 0).map(text).filter(x360) {
            let (mut node, mut parent) = (0, 0);
            if CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), 0) != 0 || CM_Get_Parent(&mut parent, node, 0) != 0 {
                return None;
            }
            let (mut name, mut service) = ([0u16; TEXT], [0u16; TEXT]);
            let mut bytes = (TEXT * 2) as u32;
            CM_Get_Device_IDW(parent, name.as_mut_ptr(), TEXT as u32, 0);
            CM_Get_DevNode_Registry_PropertyW(parent, SERVICE, null_mut(), service.as_mut_ptr(), &mut bytes, 0);
            if text(&name).contains("VIGEM") || text(&service).contains("VIGEM") {
                found.simulated += 1;
            } else if id.contains("PID_028E") {
                found.real += 1;
            }
        }
        Some(found)
    }
}
#[cfg(not(windows))]
pub fn census() -> Option<Census> {
    // Les fausses manettes des essais imitent une copie.
    cfg!(feature = "essai").then_some(Census { simulated: 1, real: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: u32 = 1;
    const COPY: u32 = 2;
    const VIGEM: Option<Census> = Some(Census { simulated: 1, real: 0 });

    struct Test {
        twins: Twins,
        now: Instant,
        census: Option<Census>,
        signed: bool,
    }
    impl Test {
        fn new(census: Option<Census>) -> Self {
            Test { twins: Twins::default(), now: Instant::now(), census, signed: false }
        }
        /// Une image plus tard ; `None` : manette absente.
        fn step(&mut self, real: Option<u64>, copy: u64) -> bool {
            self.now += Duration::from_millis(16);
            let real = real.map(|down| View { id: REAL, x360: false, signed: false, down });
            let copy = View { id: COPY, x360: true, signed: self.signed, down: copy };
            let views: Vec<View> = real.into_iter().chain([copy]).collect();
            self.twins.update(self.now, &views, self.census) == [COPY]
        }
        fn press(&mut self, real: u64, copy: u64) -> bool {
            self.step(Some(real), 0);
            self.step(Some(real), copy);
            (0..20).map(|_| self.step(Some(0), 0)).last().unwrap()
        }
    }

    #[test]
    fn copie_mise_de_cote() {
        let mut t = Test::new(VIGEM);
        assert!(t.step(Some(0), 0));
        for _ in 0..20 {
            assert!(t.press(1, 4));
        }
        // La vraie manette est cachée ou débranchée : la copie sert.
        assert!(!t.step(None, 0));
    }
    #[test]
    fn copie_de_1_up_controllers() {
        // Reconnue à son numéro, même si Windows ne la classe pas comme prévu.
        for census in [None, Some(Census { simulated: 0, real: 0 })] {
            let mut t = Test::new(census);
            t.signed = true;
            assert!(t.step(Some(0), 0));
            assert!(!t.press(0, 4));
        }
    }
    #[test]
    fn deuxieme_joueur_garde() {
        // Virtuelle, mais elle appuie seule : la vraie est cachée, c'est un autre joueur.
        let mut t = Test::new(VIGEM);
        assert!(t.step(Some(0), 0));
        assert!(!t.press(0, 4));
        assert!(!t.press(1, 0));
        // Une vraie Xbox 360 n'est jamais cachée, même si les deux joueurs appuient ensemble.
        let mut t = Test::new(Some(Census { simulated: 0, real: 1 }));
        for _ in 0..20 {
            assert!(!t.press(1, 4));
        }
    }
    #[test]
    fn sans_l_avis_de_windows() {
        let mut t = Test::new(None);
        t.step(Some(0), 0);
        for i in 1..=PROOF {
            assert_eq!(t.press(1, 4), i == PROOF);
        }
        assert!(!t.press(0, 4));
    }
}
