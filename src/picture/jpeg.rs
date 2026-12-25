//! JPEG: a imagem em quadrados de 8 por 8, cada um guardado como uma soma de ondas.
//! Lê as normais e as progressivas, que chegam primeiro desfocadas.

use alloc::vec::Vec;

use super::bits::Codes;
use super::Picture;

/// Em que ordem vêm as ondas, das largas para as finas.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50,
    43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Uma das cores da imagem, que pode ter menos pontos do que as outras.
struct Component {
    id: u8,
    across: usize,
    down: usize,
    table: usize,
    /// Quadrados por linha e por coluna, já com os que sobram na margem.
    columns: usize,
    rows: usize,
    waves: Vec<i16>,
    last: i32,
}

struct Frame {
    width: usize,
    height: usize,
    progressive: bool,
    components: Vec<Component>,
    most_across: usize,
    most_down: usize,
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    bits: u32,
    count: u32,
    /// Quantos bytes inventados já se leram depois do fim.
    missing: usize,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 24 {
            let byte = match (self.data.get(self.at), self.data.get(self.at + 1)) {
                (Some(0xff), Some(0)) => {
                    self.at += 2;
                    0xff
                }
                // Uma marca: os bits acabam aqui.
                (Some(0xff), _) | (None, _) => {
                    self.missing += 1;
                    0
                }
                (Some(byte), _) => {
                    self.at += 1;
                    *byte
                }
            };
            self.bits |= u32::from(byte) << (24 - self.count);
            self.count += 8;
        }
    }

    fn take(&mut self, count: u32) -> i32 {
        if count == 0 {
            return 0;
        }
        self.fill();
        let value = self.bits >> (32 - count);
        self.bits <<= count;
        self.count -= count;
        value as i32
    }

    fn symbol(&mut self, codes: &Codes) -> Option<u8> {
        self.fill();
        let (symbol, len) = codes.find((self.bits >> 16) as u16)?;
        self.bits <<= len;
        self.count -= len;
        Some(symbol as u8)
    }

    /// Um número com sinal: os que começam por zero são os negativos.
    fn number(&mut self, size: u32) -> i32 {
        let value = self.take(size);
        if size > 0 && value < 1 << (size - 1) { value - (1 << size) + 1 } else { value }
    }

    /// Salta para depois da próxima marca de recomeço.
    fn restart(&mut self) {
        (self.bits, self.count) = (0, 0);
        while let Some(two) = self.data.get(self.at..self.at + 2) {
            match two {
                [0xff, 0xd0..=0xd7] => {
                    self.at += 2;
                    return;
                }
                // Já é outra coisa: não há mais nada deste lado.
                [0xff, 1..=0xfe] => return,
                _ => self.at += 1,
            }
        }
    }
}

#[derive(Default)]
struct Tables {
    amounts: [Option<[u16; 64]>; 4],
    first: [Option<Codes>; 4],
    rest: [Option<Codes>; 4],
    restart: usize,
}

/// O que vem num varrimento da imagem.
struct Scan {
    from: usize,
    to: usize,
    high: u32,
    low: u32,
}

pub fn decode(data: &[u8], limit: usize) -> Option<Picture> {
    let mut tables = Tables::default();
    let mut frame: Option<Frame> = None;
    let mut plain_colors = false;
    let mut at = 2;
    while let Some([mark, kind]) = data.get(at..at + 2) {
        if *mark != 0xff || matches!(kind, 0 | 0xff) {
            at += 1;
            continue;
        }
        at += 2;
        if matches!(kind, 1 | 0xd0..=0xd8) {
            continue;
        }
        if *kind == 0xd9 {
            break;
        }
        let Some(size) = data.get(at..at + 2) else { break };
        let end = at + usize::from(u16::from_be_bytes([size[0], size[1]]));
        let Some(content) = data.get(at + 2..end) else { break };
        at = end;
        match kind {
            0xdb => read_amounts(content, &mut tables)?,
            0xc4 => read_codes(content, &mut tables)?,
            0xc0..=0xc2 if frame.is_none() => frame = Some(read_frame(content, *kind == 0xc2, limit)?),
            // Outras formas de JPEG, que quase ninguém usa.
            0xc0..=0xcf => return None,
            0xdd => tables.restart = u16::from_be_bytes([*content.first()?, *content.get(1)?]).into(),
            0xee => plain_colors = content.starts_with(b"Adobe") && content.get(11) == Some(&0),
            0xda => {
                let mut bits = Bits { data, at, bits: 0, count: 0, missing: 0 };
                // Um varrimento estragado não deita fora os anteriores.
                if read_scan(content, frame.as_mut()?, &tables, &mut bits).is_none() {
                    break;
                }
                at = bits.at;
            }
            _ => {}
        }
    }
    paint(&frame?, &tables, plain_colors, limit)
}

fn read_amounts(mut content: &[u8], tables: &mut Tables) -> Option<()> {
    while let Some((head, rest)) = content.split_first() {
        let size = if head >> 4 == 0 { 1 } else { 2 };
        let (values, rest) = rest.split_at_checked(64 * size)?;
        let mut table = [0; 64];
        for (index, value) in values.chunks_exact(size).enumerate() {
            table[usize::from(ZIGZAG[index])] = value.iter().fold(0, |value, byte| value << 8 | u16::from(*byte));
        }
        *tables.amounts.get_mut(usize::from(head & 15))? = Some(table);
        content = rest;
    }
    Some(())
}

fn read_codes(mut content: &[u8], tables: &mut Tables) -> Option<()> {
    while let Some((head, rest)) = content.split_first() {
        let (sizes, rest) = rest.split_at_checked(16)?;
        let mut counts = [0; 17];
        counts[1..].iter_mut().zip(sizes).for_each(|(count, size)| *count = u16::from(*size));
        let (symbols, rest) = rest.split_at_checked(counts.iter().map(|count| usize::from(*count)).sum())?;
        let codes = Codes::new(counts, symbols.iter().map(|symbol| u16::from(*symbol)).collect())?;
        let kind = if head >> 4 == 0 { &mut tables.first } else { &mut tables.rest };
        *kind.get_mut(usize::from(head & 15))? = Some(codes);
        content = rest;
    }
    Some(())
}

fn read_frame(content: &[u8], progressive: bool, limit: usize) -> Option<Frame> {
    let [8, h1, h0, w1, w0, count @ (1 | 3), rest @ ..] = content else { return None };
    let (height, width) = (usize::from(*h1) << 8 | usize::from(*h0), usize::from(*w1) << 8 | usize::from(*w0));
    if width == 0 || height == 0 || width * height > limit || rest.len() < 3 * usize::from(*count) {
        return None;
    }
    let parts = || rest.chunks_exact(3).take(usize::from(*count));
    // Com uma só cor, o tamanho dela não interessa.
    let shape = |part: &[u8]| if *count == 1 { (1, 1) } else { (usize::from(part[1] >> 4), usize::from(part[1] & 15)) };
    if parts().any(|part| !(1..=4).contains(&shape(part).0) || !(1..=4).contains(&shape(part).1)) {
        return None;
    }
    let most_across = parts().map(|part| shape(part).0).max()?;
    let most_down = parts().map(|part| shape(part).1).max()?;
    let mut components = Vec::new();
    for part in parts() {
        let (across, down) = shape(part);
        let (columns, rows) = (width.div_ceil(8 * most_across) * across, height.div_ceil(8 * most_down) * down);
        let mut waves = Vec::new();
        waves.try_reserve_exact(columns * rows * 64).ok()?;
        waves.resize(columns * rows * 64, 0);
        components.push(Component { id: part[0], across, down, table: usize::from(part[2]).min(3), columns, rows, waves, last: 0 });
    }
    Some(Frame { width, height, progressive, components, most_across, most_down })
}

fn read_scan(content: &[u8], frame: &mut Frame, tables: &Tables, bits: &mut Bits) -> Option<()> {
    let (count, rest) = content.split_first()?;
    let (parts, rest) = rest.split_at_checked(2 * usize::from(*count))?;
    let [from, to, steps, ..] = *rest else { return None };
    let scan = if frame.progressive {
        Scan { from: from.into(), to: to.into(), high: (steps >> 4).into(), low: (steps & 15).into() }
    } else {
        Scan { from: 0, to: 63, high: 0, low: 0 }
    };
    let good = scan.from <= scan.to && scan.to < 64 && scan.low < 14 && (scan.from > 0) <= (*count == 1);
    let only_first = !frame.progressive || scan.from > 0 || scan.to == 0;
    if !good || !only_first || parts.is_empty() {
        return None;
    }
    // Que cor é cada uma, e que códigos usa.
    let mut chosen = Vec::new();
    for part in parts.chunks_exact(2) {
        let index = frame.components.iter().position(|component| component.id == part[0])?;
        frame.components[index].last = 0;
        chosen.push((index, tables.first.get(usize::from(part[1] >> 4))?.as_ref(), tables.rest.get(usize::from(part[1] & 15))?.as_ref()));
    }
    // Uma cor sozinha vem quadrado a quadrado; juntas, aos grupos.
    let (columns, rows) = if let [(index, ..)] = chosen[..] {
        let component = &frame.components[index];
        let part = |size: usize, own: usize, most: usize| (size * own).div_ceil(most).div_ceil(8);
        (part(frame.width, component.across, frame.most_across), part(frame.height, component.down, frame.most_down))
    } else {
        (frame.width.div_ceil(8 * frame.most_across), frame.height.div_ceil(8 * frame.most_down))
    };
    let mut skip = 0;
    for group in 0..columns * rows {
        if tables.restart > 0 && group > 0 && group % tables.restart == 0 {
            bits.restart();
            skip = 0;
            frame.components.iter_mut().for_each(|component| component.last = 0);
        }
        if bits.missing > 64 {
            // Já não vem mais nada: fica o que se leu.
            return Some(());
        }
        let (x, y) = (group % columns, group / columns);
        for (index, first, rest) in &chosen {
            let component = &mut frame.components[*index];
            let (across, down) = if chosen.len() == 1 { (1, 1) } else { (component.across, component.down) };
            for block in 0..across * down {
                let place = (y * down + block / across) * component.columns + x * across + block % across;
                let waves = component.waves.get_mut(64 * place..64 * place + 64)?;
                read_block(bits, waves, &mut component.last, *first, *rest, &scan, frame.progressive, &mut skip)?;
            }
        }
    }
    Some(())
}

#[allow(clippy::too_many_arguments)]
fn read_block(
    bits: &mut Bits, waves: &mut [i16], last: &mut i32, first: Option<&Codes>, rest: Option<&Codes>, scan: &Scan, progressive: bool, skip: &mut u32,
) -> Option<()> {
    let mut at = scan.from;
    if at == 0 {
        if scan.high > 0 {
            // Mais um bit de precisão para o que já se sabe.
            waves[0] |= (bits.take(1) << scan.low) as i16;
        } else {
            let size = bits.symbol(first?)?;
            if size > 15 {
                return None;
            }
            *last = last.wrapping_add(bits.number(size.into()));
            waves[0] = (*last << scan.low) as i16;
        }
        at = 1;
    }
    if at > scan.to {
        return Some(());
    }
    let rest = rest?;
    if scan.high > 0 {
        return refine(bits, waves, rest, scan, skip);
    }
    if *skip > 0 {
        *skip -= 1;
        return Some(());
    }
    while at <= scan.to {
        let symbol = bits.symbol(rest)?;
        let (zeros, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if zeros == 15 {
                at += 16;
                continue;
            }
            // Daqui para a frente é tudo zero, e talvez também nos próximos quadrados.
            if progressive {
                *skip = (1 << zeros) - 1 + bits.take(zeros as u32) as u32;
            }
            break;
        }
        at += zeros;
        if at > 63 {
            return None;
        }
        waves[usize::from(ZIGZAG[at])] = (bits.number(size) << scan.low) as i16;
        at += 1;
    }
    Some(())
}

/// Junta um bit de precisão às ondas que já lá estão, e as novas que aparecem agora.
fn refine(bits: &mut Bits, waves: &mut [i16], codes: &Codes, scan: &Scan, skip: &mut u32) -> Option<()> {
    let one = 1i16 << scan.low;
    let improve = |bits: &mut Bits, wave: &mut i16| {
        if bits.take(1) == 1 && *wave & one == 0 {
            *wave += if *wave > 0 { one } else { -one };
        }
    };
    let mut at = scan.from;
    if *skip == 0 {
        while at <= scan.to {
            let symbol = bits.symbol(codes)?;
            let (mut zeros, size) = (symbol >> 4, symbol & 15);
            let mut new = 0;
            match size {
                0 if zeros < 15 => {
                    *skip = (1 << zeros) + bits.take(zeros.into()) as u32;
                    break;
                }
                0 => {}
                1 => new = if bits.take(1) == 1 { one } else { -one },
                _ => return None,
            }
            while at <= scan.to {
                let wave = &mut waves[usize::from(ZIGZAG[at])];
                at += 1;
                if *wave != 0 {
                    improve(bits, wave);
                } else if zeros == 0 {
                    *wave = new;
                    break;
                } else {
                    zeros -= 1;
                }
            }
        }
    }
    if *skip > 0 {
        *skip -= 1;
        for index in at..=scan.to {
            let wave = &mut waves[usize::from(ZIGZAG[index])];
            if *wave != 0 {
                improve(bits, wave);
            }
        }
    }
    Some(())
}

/// Metade do cosseno de k × 22,5°/2, a dividir pela raiz de 2 na primeira.
fn cosines() -> [[f32; 8]; 8] {
    // cos(n × 11,25°) para n de 0 a 8.
    const QUARTER: [f32; 9] = [1.0, 0.980_785_25, 0.923_879_5, 0.831_469_6, 0.707_106_77, 0.555_570_24, 0.382_683_43, 0.195_090_32, 0.0];
    let cosine = |step: usize| match step % 32 {
        step @ 0..=8 => QUARTER[step],
        step @ 9..=16 => -QUARTER[16 - step],
        step @ 17..=24 => -QUARTER[step - 16],
        step => QUARTER[32 - step],
    };
    core::array::from_fn(|x| core::array::from_fn(|wave| if wave == 0 { 0.353_553_4 } else { cosine((2 * x + 1) * wave) / 2.0 }))
}

/// Soma as ondas de um quadrado e dá os pontos dele.
fn add_waves(waves: &[i16], amounts: &[u16; 64], cosines: &[[f32; 8]; 8], out: &mut [u8], line: usize) {
    let mut half = [[0f32; 8]; 8];
    for (row, half) in half.iter_mut().enumerate() {
        let part = &waves[8 * row..8 * row + 8];
        if part.iter().all(|wave| *wave == 0) {
            continue;
        }
        let part: [f32; 8] = core::array::from_fn(|index| f32::from(part[index]) * f32::from(amounts[8 * row + index]));
        for (x, sum) in half.iter_mut().enumerate() {
            *sum = part.iter().zip(&cosines[x]).map(|(wave, cosine)| wave * cosine).sum();
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let sum: f32 = (0..8).map(|row| half[row][x] * cosines[y][row]).sum();
            out[y * line + x] = (sum + 128.5) as u8;
        }
    }
}

fn paint(frame: &Frame, tables: &Tables, plain_colors: bool, limit: usize) -> Option<Picture> {
    let cosines = cosines();
    let mut planes = Vec::new();
    for component in &frame.components {
        let line = 8 * component.columns;
        let mut plane = Vec::new();
        plane.try_reserve_exact(line * 8 * component.rows).ok()?;
        plane.resize(line * 8 * component.rows, 0);
        let amounts = tables.amounts[component.table].as_ref()?;
        for (index, waves) in component.waves.chunks_exact(64).enumerate() {
            let start = index / component.columns * 8 * line + index % component.columns * 8;
            add_waves(waves, amounts, &cosines, &mut plane[start..], line);
        }
        planes.push((plane, line, component.across, component.down));
    }
    let mut picture = Picture::new(frame.width, frame.height, limit)?;
    for (y, row) in picture.pixels.chunks_exact_mut(frame.width).enumerate() {
        for (x, dot) in row.iter_mut().enumerate() {
            let value = |index: usize| {
                let (plane, line, across, down) = &planes[index];
                i32::from(plane[y * down / frame.most_down * line + x * across / frame.most_across])
            };
            let [r, g, b] = if planes.len() == 1 {
                [value(0); 3]
            } else if plain_colors {
                [value(0), value(1), value(2)]
            } else {
                // Luz, azul e vermelho: a vista repara mais na luz.
                let (light, blue, red) = (value(0) << 16 | 0x8000, value(1) - 128, value(2) - 128);
                [light + 91_881 * red, light - 22_554 * blue - 46_802 * red, light + 116_130 * blue].map(|value| (value >> 16).clamp(0, 255))
            };
            *dot = 0xff00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32;
        }
    }
    Some(picture)
}
