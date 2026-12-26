//! Pays d'un jeu d'après le nom de son fichier.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Usa,
    Japan,
    Europe,
}

const EUROPE: [&str; 14] = [
    "Europe", "France", "Germany", "Spain", "Italy", "UK", "United Kingdom", "Australia", "Sweden", "Netherlands",
    "Portugal", "PAL", "EUR", "F",
];

/// « (Europe) » ou « (E) » : 50 Hz. Un jeu aussi vendu aux États-Unis ou au Japon y tourne
/// à 60 Hz, et c'est cette vitesse qui est choisie.
pub fn from_name(name: &str) -> Option<Region> {
    let (mut usa, mut japan, mut europe) = (false, false, false);
    for tag in name.split('(').skip(1).filter_map(|p| p.split(')').next()) {
        for word in tag.split(',').map(str::trim) {
            match word {
                "USA" | "World" | "Brazil" | "Canada" | "W" | "US" => usa = true,
                "Japan" | "Korea" | "Asia" | "Taiwan" | "JAP" | "JP" => japan = true,
                w if EUROPE.contains(&w) => europe = true,
                // Anciennes étiquettes : (U), (JUE)…
                w if !w.is_empty() && w.len() <= 3 && w.chars().all(|c| "JUE".contains(c)) => {
                    usa |= w.contains('U');
                    japan |= w.contains('J');
                    europe |= w.contains('E');
                }
                _ => {}
            }
        }
    }
    match (usa, japan, europe) {
        (true, ..) => Some(Region::Usa),
        (_, true, _) => Some(Region::Japan),
        (.., true) => Some(Region::Europe),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pays_du_nom() {
        for (name, want) in [
            ("Un jeu (USA, Europe).md", Some(Region::Usa)),
            ("Un jeu (Japan, Europe).md", Some(Region::Japan)),
            ("Un jeu (Europe) (En,Fr) (Rev 1).sms", Some(Region::Europe)),
            ("Un jeu (E) [!].sms", Some(Region::Europe)),
            ("Un jeu (JUE) [!].gen", Some(Region::Usa)),
            ("Un jeu III (J).bin", Some(Region::Japan)),
            ("Un jeu (France).md", Some(Region::Europe)),
            ("Mon jeu.md", None),
        ] {
            assert_eq!(from_name(name), want, "{name}");
        }
    }
}
