//! As listas que dizem que desenho é de cada letra (`cmap`).

use super::woff::Reader;

/// A melhor das listas de letras que o ficheiro traz.
pub fn best_map(data: &[u8]) -> Option<(usize, u16)> {
    let count = Reader::new(data, 2).u16()?;
    let mut best: Option<(u32, usize, u16)> = None;
    for index in 0..usize::from(count) {
        let mut entry = Reader::new(data, 4 + 8 * index);
        let (platform, encoding, at) = (entry.u16()?, entry.u16()?, entry.u32()? as usize);
        let Some(kind) = Reader::new(data, at).u16().filter(|kind| matches!(kind, 0 | 4 | 6 | 12)) else { continue };
        let is_symbol = (platform, encoding) == (3, 0);
        let worth = match (platform, encoding) {
            (3, 10) | (0, 4 | 6) => 5,
            (3, 1) | (0, 0..=3) => 4,
            (3, 0) => 3,
            (1, 0) => 1,
            _ => continue,
        };
        if best.is_none_or(|best| worth > best.0) {
            best = Some((worth, at, kind | if is_symbol { 0x100 } else { 0 }));
        }
    }
    best.map(|(_, at, kind)| (at, kind))
}

/// O desenho desta letra, na lista que começa em `at`.
pub fn look_up(data: &[u8], at: usize, kind: u16, code: u32) -> Option<u16> {
    let word = |at: usize| Reader::new(data, at).u16();
    match kind {
        0 => data.get(at + 6 + usize::try_from(code).ok().filter(|code| *code < 256)?).map(|glyph| u16::from(*glyph)),
        6 => {
            let first = u32::from(word(at + 6)?);
            let place = code.checked_sub(first).filter(|place| *place < u32::from(word(at + 8).unwrap_or(0)))?;
            word(at + 10 + 2 * place as usize)
        }
        4 => {
            let code = u16::try_from(code).ok()?;
            let twice = usize::from(word(at + 6)?);
            let (mut low, mut high) = (0, twice / 2);
            while low < high {
                let middle = (low + high) / 2;
                if word(at + 14 + 2 * middle)? < code { low = middle + 1 } else { high = middle }
            }
            let own = |part: usize| at + 16 + part * twice + 2 * low;
            let first = word(own(1)).filter(|first| *first <= code && low < twice / 2)?;
            let (shift, far) = (word(own(2))?, word(own(3))?);
            if far == 0 {
                return Some(code.wrapping_add(shift));
            }
            word(own(3) + usize::from(far) + 2 * usize::from(code - first)).filter(|glyph| *glyph != 0).map(|glyph| glyph.wrapping_add(shift))
        }
        _ => {
            let long = |at: usize| Reader::new(data, at).u32();
            let (mut low, mut high) = (0, long(at + 12)? as usize);
            while low < high {
                let middle = (low + high) / 2;
                let own = at + 16 + 12 * middle;
                match code {
                    _ if code < long(own)? => high = middle,
                    _ if code > long(own + 4)? => low = middle + 1,
                    _ => return u16::try_from(long(own + 8)? + code - long(own)?).ok(),
                }
            }
            None
        }
    }
}
