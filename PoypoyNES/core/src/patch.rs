//! Correctifs IPS et BPS (traductions, hacks) appliqués au chargement.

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
    #[test]
    fn ips_simple_et_repetition() {
        let mut p = b"PATCH".to_vec();
        p.extend([0, 0, 1, 0, 2, 9, 8]);
        p.extend([0, 0, 5, 0, 0, 0, 3, 7]);
        p.extend(b"EOF");
        assert_eq!(super::apply(&[1, 1, 1, 1], &p).unwrap(), [1, 9, 8, 1, 0, 7, 7, 7]);
    }
}
