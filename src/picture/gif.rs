//! GIF: até 256 cores. Das que se mexem, só se vê a primeira imagem.

use alloc::vec::Vec;

use super::Picture;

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

    fn palette(&mut self, flags: u8) -> Option<&'a [u8]> {
        if flags & 0x80 == 0 { Some(&[]) } else { self.take(3 << (1 + (flags & 7))) }
    }
}

pub fn decode(data: &[u8], limit: usize) -> Option<Picture> {
    let mut reader = Reader(data.get(6..)?);
    let (width, height) = (reader.size()?, reader.size()?);
    let mut picture = Picture::new(width, height, limit)?;
    let flags = reader.byte()?;
    reader.take(2)?;
    let everywhere = reader.palette(flags)?;
    let mut clear = None;
    loop {
        match reader.byte()? {
            0x21 => {
                let kind = reader.byte()?;
                let content = reader.blocks();
                if let (0xf9, [flags, _, _, index, ..]) = (kind, &content[..]) {
                    clear = (flags & 1 == 1).then_some(*index);
                }
            }
            0x2c => {
                let (left, top, w, h) = (reader.size()?, reader.size()?, reader.size()?, reader.size()?);
                let flags = reader.byte()?;
                let own = reader.palette(flags)?;
                let palette = if own.is_empty() { everywhere } else { own };
                let smallest = u32::from(reader.byte()?);
                let dots = unpack(&reader.blocks(), smallest, w.checked_mul(h)?.min(limit))?;
                for (line, row) in dots.chunks(w.max(1)).enumerate() {
                    let y = top + if flags & 0x40 == 0 { line } else { interlaced(line, h) };
                    if y >= height {
                        continue;
                    }
                    for (x, index) in row.iter().enumerate().take(width.saturating_sub(left)) {
                        if let (true, Some(color)) = (clear != Some(*index), palette.get(3 * usize::from(*index)..).and_then(|rest| rest.get(..3))) {
                            let [r, g, b] = [0, 1, 2].map(|channel| u32::from(color[channel]));
                            picture.pixels[y * width + left + x] = 0xff00_0000 | r << 16 | g << 8 | b;
                        }
                    }
                }
                return Some(picture);
            }
            _ => return None,
        }
    }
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
