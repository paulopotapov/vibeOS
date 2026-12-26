//! GIF: até 256 cores, e quase sempre várias imagens umas atrás das outras.

use alloc::vec::Vec;

use super::reel::{After, Script, Shot};

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(part)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|part| part[0])
    }

    fn size(&mut self) -> Option<usize> {
        self.take(2).map(|part| usize::from(part[0]) | usize::from(part[1]) << 8)
    }

    /// Blocos com o tamanho à frente, até vir um vazio.
    fn blocks(&mut self) -> Vec<u8> {
        let mut data = Vec::new();
        while let Some(len @ 1..) = self.byte() {
            let len = usize::from(len).min(self.0.len());
            data.extend_from_slice(self.take(len).unwrap_or(&[]));
        }
        data
    }

    fn skip_blocks(&mut self) {
        while let Some(len @ 1..) = self.byte() {
            self.0 = self.0.get(usize::from(len)..).unwrap_or(&[]);
        }
    }

    fn palette(&mut self, flags: u8) -> Option<&'a [u8]> {
        if flags & 0x80 == 0 { Some(&[]) } else { self.take(3 << (1 + (flags & 7))) }
    }
}

/// As imagens que o ficheiro traz. Os pontos de cada uma leem-se só quando for a vez dela.
pub fn shots(data: &[u8], most: usize) -> Option<Script> {
    let mut reader = Reader(data.get(6..)?);
    // Se o ficheiro não disser quantas vezes, vê-se uma.
    let mut script = Script { width: reader.size()?, height: reader.size()?, plays: 1, shots: Vec::new() };
    let flags = reader.byte()?;
    reader.take(2)?;
    reader.palette(flags)?;
    let (mut clear, mut wait, mut after) = (None, 0, After::Keep);
    while script.shots.len() < most {
        match reader.byte() {
            Some(0x21) => {
                let kind = reader.byte()?;
                let content = reader.blocks();
                match (kind, &content[..]) {
                    (0xf9, [flags, low, high, index, ..]) => {
                        clear = (flags & 1 == 1).then_some(*index);
                        wait = 10 * (u32::from(*low) | u32::from(*high) << 8);
                        after = match flags >> 2 & 7 {
                            2 => After::Clear,
                            3 | 4 => After::Restore,
                            _ => After::Keep,
                        };
                    }
                    // Quantas vezes se repete depois da primeira. Com zero nunca para.
                    (0xff, [b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 1, low, high, ..]) => {
                        let again = u32::from(*low) | u32::from(*high) << 8;
                        script.plays = if again == 0 { 0 } else { again + 1 };
                    }
                    _ => {}
                }
            }
            Some(0x2c) => {
                let at = data.len() - reader.0.len();
                let area = [reader.size()?, reader.size()?, reader.size()?, reader.size()?];
                script.shots.push(Shot { area, wait, after, is_over: true, at, end: data.len(), clear });
                (clear, wait, after) = (None, 0, After::Keep);
                let flags = reader.byte()?;
                // Uma que chega cortada fica com o que trouxe.
                if reader.palette(flags).is_none() || reader.byte().is_none() {
                    break;
                }
                reader.skip_blocks();
            }
            _ => break,
        }
    }
    Some(script)
}

pub fn shot(data: &[u8], shot: &Shot, limit: usize) -> Option<Vec<u32>> {
    let mut reader = Reader(data.get(10..)?);
    let flags = reader.byte()?;
    reader.take(2)?;
    let everywhere = reader.palette(flags)?;
    let mut reader = Reader(data.get(shot.at + 8..)?);
    let flags = reader.byte()?;
    let own = reader.palette(flags)?;
    let palette = if own.is_empty() { everywhere } else { own };
    let [_, _, w, h] = shot.area;
    let count = w.checked_mul(h).filter(|count| (1..=limit).contains(count))?;
    let smallest = u32::from(reader.byte()?);
    let dots = unpack(&reader.blocks(), smallest, count)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).ok()?;
    pixels.resize(count, 0);
    for (line, row) in dots.chunks(w).enumerate() {
        let y = if flags & 0x40 == 0 { line } else { interlaced(line, h) };
        for (dot, index) in pixels[y * w..].iter_mut().zip(row).filter(|(_, index)| shot.clear != Some(**index)) {
            if let Some([r, g, b]) = palette.get(3 * usize::from(*index)..).and_then(|rest| rest.first_chunk::<3>()) {
                *dot = u32::from_be_bytes([255, *r, *g, *b]);
            }
        }
    }
    Some(pixels)
}

/// Em que linha cai a que vem em `index`: primeiro de 8 em 8, depois as do meio.
fn interlaced(index: usize, height: usize) -> usize {
    let mut index = index;
    for (start, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
        let count = height.saturating_sub(start).div_ceil(step);
        if index < count {
            return start + index * step;
        }
        index -= count;
    }
    height
}

/// LZW: cada código novo é um dos anteriores com mais uma cor no fim.
fn unpack(data: &[u8], smallest: u32, limit: usize) -> Option<Vec<u8>> {
    if !(1..=8).contains(&smallest) {
        return None;
    }
    let (clear, end) = (1usize << smallest, (1usize << smallest) + 1);
    // De que código vem cada um, a cor que junta e o tamanho.
    let mut table: Vec<(u16, u8, u16)> = (0..=end).map(|index| (0, index as u8, 1)).collect();
    let mut out: Vec<u8> = Vec::new();
    let (mut size, mut last): (u32, Option<usize>) = (smallest + 1, None);
    let (mut bits, mut count, mut bytes) = (0u32, 0, data.iter());
    while out.len() < limit {
        while count < size {
            let Some(byte) = bytes.next() else { return Some(out) };
            bits |= u32::from(*byte) << count;
            count += 8;
        }
        let code = (bits & ((1 << size) - 1)) as usize;
        bits >>= size;
        count -= size;
        if code == clear {
            table.truncate(end + 1);
            (size, last) = (smallest + 1, None);
            continue;
        }
        if code == end || code > table.len() || code == table.len() && last.is_none() {
            break;
        }
        let known = if code < table.len() { code } else { last? };
        // As cores saem do fim para o princípio.
        let start = out.len();
        let len = usize::from(table[known].2);
        out.resize(start + len, 0);
        let mut at = known;
        for place in out[start..].iter_mut().rev() {
            *place = table[at].1;
            at = table[at].0.into();
        }
        let first = out[start];
        if code == table.len() {
            out.push(first);
        }
        if let Some(last) = last {
            if table.len() < 4096 {
                table.push((last as u16, first, table[last].2.saturating_add(1)));
                if table.len() == 1 << size && size < 12 {
                    size += 1;
                }
            }
        }
        last = Some(code);
    }
    out.truncate(limit);
    Some(out)
}
