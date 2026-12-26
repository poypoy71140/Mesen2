//! Correctifs IPS et BPS (traductions, hacks) appliqués au chargement.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// Ni IPS ni BPS, ou fichier coupé.
    Damaged,
    /// Prévu pour une autre version du jeu.
    OtherGame,
}

/// Applique un correctif à un fichier de jeu et vérifie ce qui peut l'être. Un BPS connaît
/// l'empreinte du jeu qu'il attend ; un IPS n'en dit rien, on regarde donc seulement si le
/// résultat ressemble encore à un jeu.
pub fn apply_to_game(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, Problem> {
    let direct = apply(rom, patch);
    // En-tête écrasé, ou autre empreinte : correctif fait pour un fichier sans en-tête ?
    let bare = direct.as_ref().is_none_or(|out| !out.starts_with(&rom[..rom.len().min(4)]));
    if let Some(out) = direct.filter(|out| plausible(rom, out)) {
        return Ok(out);
    }
    if bare && rom.starts_with(b"NES\x1a") || rom.starts_with(b"FDS\x1a") {
        let (head, body) = rom.split_at(rom.len().min(16));
        if let Some(out) = apply(body, patch) {
            let out = [head, &out].concat();
            if plausible(rom, &out) {
                return Ok(out);
            }
        }
    }
    Err(refusal(patch))
}
/// Même chose pour une cartouche d'une autre console, dont on ne sait pas vérifier le contenu.
pub fn apply_to_other(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, Problem> {
    // Beaucoup de fichiers de Super Nintendo ont 512 octets de trop, que le BPS ne connaît pas.
    let bare = || rom.get(512..).filter(|_| patch.starts_with(b"BPS1") && rom.len() % 1024 == 512);
    apply(rom, patch).or_else(|| apply(bare()?, patch)).ok_or_else(|| refusal(patch))
}
fn refusal(patch: &[u8]) -> Problem {
    let readable = patch.starts_with(b"PATCH") && ips(&[], &patch[5..]).is_some() || patch.starts_with(b"BPS1");
    if readable { Problem::OtherGame } else { Problem::Damaged }
}

fn plausible(rom: &[u8], out: &[u8]) -> bool {
    const DISK: &[u8] = b"\x01*NINTENDO-HVC*";
    if rom.starts_with(b"NES\x1a") {
        // Le programme commence à l'adresse rangée à la fin de sa puce, toujours dans la cartouche.
        let starts = |d: &[u8]| {
            let end = 16 + if d[6] & 4 != 0 { 512 } else { 0 } + d[4] as usize * 0x4000;
            d.get(end.wrapping_sub(3)).is_some_and(|high| *high >= 0x80)
        };
        rom.len() > 16 && out.len() > 16 && out.starts_with(b"NES\x1a") && (starts(out) || !starts(rom))
    } else {
        out.starts_with(DISK) || out.starts_with(b"FDS\x1a") && out.get(16..).is_some_and(|d| d.starts_with(DISK))
    }
}

pub fn apply(rom: &[u8], patch: &[u8]) -> Option<Vec<u8>> {
    if patch.starts_with(b"PATCH") {
        ips(rom, &patch[5..])
    } else if patch.starts_with(b"BPS1") {
        bps(rom, patch)
    } else {
        None
    }
}

const MAX: usize = 64 << 20;

fn ips(rom: &[u8], mut p: &[u8]) -> Option<Vec<u8>> {
    let mut out = rom.to_vec();
    let mut take = |n: usize| -> Option<&[u8]> {
        let (a, b) = p.split_at_checked(n)?;
        p = b;
        Some(a)
    };
    loop {
        let h = take(3)?;
        if h == b"EOF" {
            if let Some(t) = take(3) {
                out.truncate(be(t));
            }
            return Some(out);
        }
        let at = be(h);
        let len = be(take(2)?);
        let (len, fill) = if len > 0 { (len, None) } else { (be(take(2)?), Some(take(1)?[0])) };
        if out.len() < at + len {
            out.resize(at + len, 0);
        }
        match fill {
            Some(v) => out[at..at + len].fill(v),
            None => out[at..at + len].copy_from_slice(take(len)?),
        }
    }
}
fn be(b: &[u8]) -> usize {
    b.iter().fold(0, |a, x| a << 8 | *x as usize)
}

fn bps(rom: &[u8], patch: &[u8]) -> Option<Vec<u8>> {
    let end = patch.len().checked_sub(12)?;
    let foot = |i: usize| u32::from_le_bytes(patch[end + i..end + i + 4].try_into().unwrap());
    if crc32fast::hash(rom) != foot(0) {
        return None; // prévu pour une autre version du jeu
    }
    let mut i = 4;
    let mut num = || -> Option<usize> {
        let (mut v, mut shift) = (0usize, 1usize);
        loop {
            let x = *patch[..end].get(i)?;
            i += 1;
            v = v.checked_add((x as usize & 0x7F).checked_mul(shift)?)?;
            if x & 0x80 != 0 {
                return Some(v);
            }
            shift = shift.checked_mul(128)?;
            v = v.checked_add(shift)?;
        }
    };
    let (_, size, meta) = (num()?, num()?, num()?);
    if size > MAX {
        return None;
    }
    i += meta;
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let (mut src, mut dst) = (0i64, 0i64);
    while i < end {
        let mut num = || -> Option<usize> {
            let (mut v, mut shift) = (0usize, 1usize);
            loop {
                let x = *patch[..end].get(i)?;
                i += 1;
                v = v.checked_add((x as usize & 0x7F).checked_mul(shift)?)?;
                if x & 0x80 != 0 {
                    return Some(v);
                }
                shift = shift.checked_mul(128)?;
                v = v.checked_add(shift)?;
            }
        };
        let cmd = num()?;
        let len = (cmd >> 2) + 1;
        if out.len() + len > size {
            return None;
        }
        let offset = if cmd & 2 != 0 {
            let n = num()?;
            (n >> 1) as i64 * if n & 1 != 0 { -1 } else { 1 }
        } else {
            0
        };
        match cmd & 3 {
            0 => out.extend_from_slice(rom.get(out.len()..out.len() + len)?),
            1 => {
                out.extend_from_slice(patch[..end].get(i..i + len)?);
                i += len;
            }
            2 => {
                src += offset;
                let s = usize::try_from(src).ok()?;
                out.extend_from_slice(rom.get(s..s + len)?);
                src += len as i64;
            }
            _ => {
                dst += offset;
                for _ in 0..len {
                    out.push(*out.get(usize::try_from(dst).ok()?)?);
                    dst += 1;
                }
            }
        }
    }
    (out.len() == size && crc32fast::hash(&out) == foot(4)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::{apply_to_game, Problem};

    /// Cartouche de 16 Ko qui démarre en C000.
    fn game() -> Vec<u8> {
        let mut d = b"NES\x1a\x01\0\0\0\0\0\0\0\0\0\0\0".to_vec();
        d.resize(16 + 0x4000, 0xEA);
        d[16 + 0x3FFC..16 + 0x3FFE].copy_from_slice(&[0, 0xC0]);
        d
    }
    fn ips(at: u16, bytes: &[u8]) -> Vec<u8> {
        let mut p = b"PATCH\0".to_vec();
        p.extend(at.to_be_bytes());
        p.extend((bytes.len() as u16).to_be_bytes());
        p.extend(bytes);
        p.extend(b"EOF");
        p
    }
    #[test]
    fn correctif_avec_ou_sans_en_tete() {
        assert_eq!(apply_to_game(&game(), &ips(20, b"FR")).unwrap()[20..22], *b"FR");
        // Écrit sur l'en-tête : c'était un correctif pour le fichier nu.
        let out = apply_to_game(&game(), &ips(0, b"FR")).unwrap();
        assert_eq!((&out[..4], &out[16..18]), (&b"NES\x1a"[..], &b"FR"[..]));
    }
    #[test]
    fn correctif_refuse() {
        assert_eq!(apply_to_game(&game(), b"PATCH\0\0"), Err(Problem::Damaged));
        assert_eq!(apply_to_game(&game(), b"bonjour"), Err(Problem::Damaged));
        // Le jeu ne démarrerait plus, même en décalant.
        let mut big = game();
        big.resize(16 + 0x6000, 0);
        assert_eq!(apply_to_game(&big, &ips(0x4000, &[0; 16])), Err(Problem::OtherGame));
        assert_eq!(apply_to_game(&game(), &ips(0x3FF0, &[0; 0x20])), Err(Problem::OtherGame));
    }
    #[test]
    fn ips_simple_et_repetition() {
        let mut p = b"PATCH".to_vec();
        p.extend([0, 0, 1, 0, 2, 9, 8]);
        p.extend([0, 0, 5, 0, 0, 0, 3, 7]);
        p.extend(b"EOF");
        assert_eq!(super::apply(&[1, 1, 1, 1], &p).unwrap(), [1, 9, 8, 1, 0, 7, 7, 7]);
    }
}
