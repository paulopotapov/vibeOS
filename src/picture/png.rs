//! PNG: linhas de pontos, cada uma escrita como a diferença para as vizinhas.

use alloc::vec::Vec;

use super::inflate::zlib;
use super::Picture;

struct Header {
    width: usize,
    height: usize,
    depth: usize,
    kind: u8,
    /// Vem primeiro aos saltos, para se ver logo alguma coisa.
    interlaced: bool,
}

pub fn decode(data: &[u8], limit: usize) -> Option<Picture> {
    let mut rest = data.get(8..)?;
    let mut header = None;
    let (mut palette, mut clear, mut packed): (&[u8], &[u8], Vec<u8>) = (&[], &[], Vec::new());
    while let Some((len, after)) = rest.split_first_chunk::<4>() {
        let len = u32::from_be_bytes(*len) as usize;
        let Some((name, after)) = after.split_first_chunk::<4>() else { break };
        let content = &after[..len.min(after.len())];
        match name {
            b"IHDR" => {
                let [a, b, c, d, e, f, g, h, depth, kind, 0, 0, interlaced @ 0..=1] = *content else { return None };
                let good = matches!((kind, depth), (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) | (2 | 4 | 6, 8 | 16));
                header = Some(Header {
                    width: u32::from_be_bytes([a, b, c, d]) as usize,
                    height: u32::from_be_bytes([e, f, g, h]) as usize,
                    depth: depth.into(),
                    kind,
                    interlaced: interlaced == 1,
                })
                .filter(|_| good);
            }
            b"PLTE" => palette = content,
            b"tRNS" => clear = content,
            b"IDAT" => packed.extend_from_slice(content),
            b"IEND" => break,
            _ => {}
        }
        // Depois do conteúdo vem uma soma de controlo, que não faz falta.
        rest = after.get(len.saturating_add(4)..).unwrap_or(&[]);
    }
    let header = header?;
    let mut picture = Picture::new(header.width, header.height, limit)?;
    let channels = match header.kind {
        2 => 3,
        4 => 2,
        6 => 4,
        _ => 1,
    };
    let bits = channels * header.depth;
    // Cada passagem: onde começa e de quanto em quanto anda.
    let passes: &[[usize; 4]] = if header.interlaced {
        &[[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]]
    } else {
        &[[0, 0, 1, 1]]
    };
    let size = |[x, y, step_x, step_y]: [usize; 4]| {
        (header.width.saturating_sub(x).div_ceil(step_x), header.height.saturating_sub(y).div_ceil(step_y))
    };
    let total = passes.iter().map(|pass| size(*pass)).filter(|(w, _)| *w > 0).map(|(w, h)| h * (1 + (w * bits).div_ceil(8))).sum();
    let mut data = zlib(&packed, total)?;
    data.resize(total, 0);
    let mut data = &mut data[..];
    for pass in passes {
        let (width, height) = size(*pass);
        if width == 0 {
            continue;
        }
        let line = (width * bits).div_ceil(8);
        let (part, after) = data.split_at_mut(height * (1 + line));
        data = after;
        undo_filters(part, line, bits.div_ceil(8))?;
        for (row, line) in part.chunks_exact(1 + line).enumerate() {
            let start = (pass[1] + row * pass[3]) * header.width + pass[0];
            let places = picture.pixels[start..].iter_mut().step_by(pass[2]).take(width);
            places.enumerate().for_each(|(x, dot)| *dot = color(&header, &line[1..], x, palette, clear));
        }
    }
    Some(picture)
}

fn color(header: &Header, line: &[u8], x: usize, palette: &[u8], clear: &[u8]) -> u32 {
    let depth = header.depth;
    // O valor inteiro de um canal, de 1 a 16 bits.
    let raw = |channel: usize, channels: usize| {
        let at = (x * channels + channel) * depth;
        match depth {
            16 => u32::from(line[at / 8]) << 8 | u32::from(line[at / 8 + 1]),
            _ => u32::from(line[at / 8]) >> (8 - depth - at % 8) & ((1 << depth) - 1),
        }
    };
    let short = |value: u32| match depth {
        16 => value >> 8,
        _ => value * 255 / ((1 << depth) - 1),
    };
    // Uma cor escolhida para não se ver.
    let is_clear = |channel: usize, value: u32| clear.get(2 * channel..2 * channel + 2).is_some_and(|two| u32::from(two[0]) << 8 | u32::from(two[1]) == value);
    let (alpha, r, g, b) = match header.kind {
        0 => {
            let value = raw(0, 1);
            (if is_clear(0, value) { 0 } else { 255 }, short(value), short(value), short(value))
        }
        2 => {
            let [r, g, b] = [0, 1, 2].map(|channel| raw(channel, 3));
            let hidden = is_clear(0, r) && is_clear(1, g) && is_clear(2, b);
            (if hidden { 0 } else { 255 }, short(r), short(g), short(b))
        }
        3 => {
            let index = raw(0, 1) as usize;
            let part = |channel: usize| palette.get(3 * index + channel).copied().unwrap_or(0).into();
            (clear.get(index).copied().unwrap_or(255).into(), part(0), part(1), part(2))
        }
        4 => {
            let value = short(raw(0, 2));
            (short(raw(1, 2)), value, value, value)
        }
        _ => (short(raw(3, 4)), short(raw(0, 4)), short(raw(1, 4)), short(raw(2, 4))),
    };
    alpha << 24 | r << 16 | g << 8 | b
}

/// `step` são os bytes de um ponto: é com o ponto ao lado que se compara.
fn undo_filters(data: &mut [u8], line: usize, step: usize) -> Option<()> {
    let mut above = Vec::from([0]);
    above.resize(line, 0);
    for row in data.chunks_exact_mut(1 + line) {
        let (filter, row) = row.split_first_mut()?;
        for x in 0..line {
            let left = if x >= step { row[x - step] } else { 0 };
            let up = above[x];
            let add = match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => {
                    let corner = if x >= step { above[x - step] } else { 0 };
                    let guess = i32::from(left) + i32::from(up) - i32::from(corner);
                    let far = |value: u8| (guess - i32::from(value)).abs();
                    if far(left) <= far(up) && far(left) <= far(corner) {
                        left
                    } else if far(up) <= far(corner) {
                        up
                    } else {
                        corner
                    }
                }
                _ => return None,
            };
            row[x] = row[x].wrapping_add(add);
        }
        above.copy_from_slice(row);
    }
    Some(())
}
