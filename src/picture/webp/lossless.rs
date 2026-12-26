//! WebP sem perdas: os pontos saem exatamente como entraram. Antes de os guardar, quem
//! escreveu a imagem mudou-os para gastarem menos, e aqui desfaz-se tudo pela ordem contrária.

use alloc::vec::Vec;

use crate::picture::bits::{Codes, Reader};
use crate::picture::Picture;

/// Os símbolos do verde: os 256 valores, os tamanhos das repetições, e as cores recentes.
const LENGTHS: usize = 24;
/// Onde ficam os vizinhos que se repetem mais: quantas linhas acima, e quantos pontos à
/// esquerda mais oito.
#[rustfmt::skip]
const NEAR: [u8; 120] = [
    0x18, 0x07, 0x17, 0x19, 0x28, 0x06, 0x27, 0x29, 0x16, 0x1a, 0x26, 0x2a, 0x38, 0x05, 0x37, 0x39, 0x15, 0x1b, 0x36, 0x3a, 0x25, 0x2b, 0x48, 0x04,
    0x47, 0x49, 0x14, 0x1c, 0x35, 0x3b, 0x46, 0x4a, 0x24, 0x2c, 0x58, 0x45, 0x4b, 0x34, 0x3c, 0x03, 0x57, 0x59, 0x13, 0x1d, 0x56, 0x5a, 0x23, 0x2d,
    0x44, 0x4c, 0x55, 0x5b, 0x33, 0x3d, 0x68, 0x02, 0x67, 0x69, 0x12, 0x1e, 0x66, 0x6a, 0x22, 0x2e, 0x54, 0x5c, 0x43, 0x4d, 0x65, 0x6b, 0x32, 0x3e,
    0x78, 0x01, 0x77, 0x79, 0x53, 0x5d, 0x11, 0x1f, 0x64, 0x6c, 0x42, 0x4e, 0x76, 0x7a, 0x21, 0x2f, 0x75, 0x7b, 0x31, 0x3f, 0x63, 0x6d, 0x52, 0x5e,
    0x00, 0x74, 0x7c, 0x41, 0x4f, 0x10, 0x20, 0x62, 0x6e, 0x30, 0x73, 0x7d, 0x51, 0x5f, 0x40, 0x72, 0x7e, 0x61, 0x6f, 0x50, 0x71, 0x7f, 0x60, 0x70,
];
/// Mais grupos de códigos do que qualquer imagem a sério tem.
const MAX_GROUPS: usize = 4096;

/// Um código que só tem um símbolo não gasta bits nenhuns.
enum Code {
    One(usize),
    Many(Codes),
}

impl Code {
    fn read(reader: &mut Reader, alphabet: usize) -> Option<Self> {
        let mut lengths = Vec::new();
        lengths.resize(alphabet, 0u8);
        if reader.take(1) == 1 {
            let is_pair = reader.take(1) == 1;
            let size = if reader.take(1) == 1 { 8 } else { 1 };
            *lengths.get_mut(reader.take(size))? = 1;
            if is_pair {
                *lengths.get_mut(reader.take(8))? = 1;
            }
        } else {
            const ORDER: [usize; 19] = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
            let count = 4 + reader.take(4);
            let mut small = [0; 19];
            ORDER.get(..count)?.iter().for_each(|place| small[*place] = reader.take(3) as u8);
            let small = Self::new(&small)?;
            let mut left = if reader.take(1) == 1 {
                let size = 2 + 2 * reader.take(3) as u32;
                2 + reader.take(size)
            } else {
                alphabet
            };
            let (mut at, mut last) = (0, 8);
            while at < alphabet && left > 0 {
                left -= 1;
                let (value, times) = match small.next(reader)? {
                    16 => (last, 3 + reader.take(2)),
                    17 => (0, 3 + reader.take(3)),
                    18 => (0, 11 + reader.take(7)),
                    len => (len as u8, 1),
                };
                if value > 0 {
                    last = value;
                }
                lengths.get_mut(at..at + times)?.fill(value);
                at += times;
            }
        }
        if reader.is_past_the_end() { None } else { Self::new(&lengths) }
    }

    /// Os códigos têm de encher a árvore toda: sem buracos e sem sobras.
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut used = lengths.iter().enumerate().filter(|(_, len)| **len > 0);
        let first = used.next()?;
        if used.next().is_none() {
            return Some(Code::One(first.0));
        }
        let room: u32 = lengths.iter().filter(|len| **len > 0).map(|len| 1 << 15 >> *len).sum();
        if room == 1 << 15 { Codes::from_lengths(lengths).map(Code::Many) } else { None }
    }

    fn next(&self, reader: &mut Reader) -> Option<usize> {
        match self {
            Code::One(symbol) => Some(*symbol),
            Code::Many(codes) => reader.symbol(codes),
        }
    }
}

/// Os números grandes: o código diz mais ou menos quanto é, e os bits a seguir o resto.
fn number(reader: &mut Reader, code: usize) -> usize {
    if code < 4 {
        return code + 1;
    }
    let extra = (code - 2) / 2;
    ((2 + code % 2) << extra) + reader.take(extra as u32) + 1
}

/// Um quadradinho de `1 << bits` pontos de lado partilha a mesma informação.
struct Blocks {
    bits: u32,
    across: usize,
    dots: Vec<u32>,
}

impl Blocks {
    fn read(reader: &mut Reader, width: usize, height: usize) -> Option<Self> {
        let bits = 2 + reader.take(3) as u32;
        let across = width.div_ceil(1 << bits);
        Some(Self { bits, across, dots: read_dots(reader, across, height.div_ceil(1 << bits), false)? })
    }

    fn row(&self, y: usize) -> &[u32] {
        let start = (y >> self.bits) * self.across;
        &self.dots[start..start + self.across]
    }
}

/// O que se fez à imagem para ela gastar menos.
enum Change {
    /// Cada ponto é a diferença para o que se adivinhava pelos vizinhos.
    Guessed(Blocks),
    /// O vermelho e o azul são a diferença para o que o verde fazia esperar.
    Mixed(Blocks),
    /// O verde foi tirado ao vermelho e ao azul.
    LessGreen,
    /// Poucas cores: cada ponto é um número numa lista, e podem vir vários juntos.
    Listed { colors: Vec<u32>, bits: u32 },
}

/// O bocado "VP8L", que traz o tamanho da imagem.
pub fn decode(data: &[u8], limit: usize) -> Option<Picture> {
    let (0x2f, data) = data.split_first()? else { return None };
    let mut reader = Reader::new(data);
    let (width, height) = (1 + reader.take(14), 1 + reader.take(14));
    let has_alpha = reader.take(1) == 1;
    if reader.take(3) != 0 || width * height > limit {
        return None;
    }
    let mut pixels = decode_dots(&mut reader, width, height)?;
    if !has_alpha {
        pixels.iter_mut().for_each(|dot| *dot |= 0xff00_0000);
    }
    Some(Picture { width, height, pixels })
}

/// Os pontos de uma imagem de que já se sabe o tamanho.
pub fn decode_dots(reader: &mut Reader, width: usize, height: usize) -> Option<Vec<u32>> {
    let mut changes: Vec<Change> = Vec::new();
    let mut packed = width;
    while reader.take(1) == 1 {
        let kind = reader.take(2);
        let change = match kind {
            0 => Change::Guessed(Blocks::read(reader, packed, height)?),
            1 => Change::Mixed(Blocks::read(reader, packed, height)?),
            2 => Change::LessGreen,
            _ => {
                let count = 1 + reader.take(8);
                let mut colors = read_dots(reader, count, 1, false)?;
                for index in 1..count {
                    colors[index] = add(colors[index], colors[index - 1]);
                }
                let bits = match count {
                    0..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                packed = packed.div_ceil(1 << bits);
                Change::Listed { colors, bits }
            }
        };
        // Cada mudança só se pode fazer uma vez.
        if changes.iter().any(|other| core::mem::discriminant(other) == core::mem::discriminant(&change)) {
            return None;
        }
        changes.push(change);
    }
    let mut dots = read_dots(reader, packed, height, true)?;
    while let Some(change) = changes.pop() {
        match change {
            Change::Guessed(blocks) => undo_guesses(&mut dots, packed, &blocks),
            Change::Mixed(blocks) => undo_mix(&mut dots, packed, &blocks),
            Change::LessGreen => dots.iter_mut().for_each(|dot| {
                let green = *dot >> 8 & 255;
                *dot = add(*dot, green << 16 | green);
            }),
            Change::Listed { colors, bits } => {
                // Só uma lista muda a largura, e só há uma.
                dots.try_reserve_exact(width * height - dots.len()).ok()?;
                dots.resize(width * height, 0);
                let size = 8 >> bits;
                // Do fim para o princípio, para não escrever em cima do que falta ler.
                for y in (0..height).rev() {
                    for x in (0..width).rev() {
                        let many = dots[y * packed + (x >> bits)] >> 8 & 255;
                        let index = many >> ((x & ((1 << bits) - 1)) * size) & ((1 << size) - 1);
                        dots[y * width + x] = colors.get(index as usize).copied().unwrap_or(0);
                    }
                }
                packed = width;
            }
        }
    }
    Some(dots)
}

/// Os cinco códigos com que se lê um bocado da imagem.
struct Group {
    green: Code,
    red: Code,
    blue: Code,
    alpha: Code,
    distance: Code,
}

/// Só a imagem principal pode mudar de códigos a meio.
fn read_dots(reader: &mut Reader, width: usize, height: usize, is_main: bool) -> Option<Vec<u32>> {
    let recent_bits = if reader.take(1) == 1 { Some(reader.take(4) as u32).filter(|bits| (1..=11).contains(bits))? } else { 0 };
    let mut recent = Vec::new();
    recent.resize(if recent_bits > 0 { 1 << recent_bits } else { 0 }, 0u32);
    let map = if is_main && reader.take(1) == 1 { Some(Blocks::read(reader, width, height)?) } else { None };
    let which = |dot: u32| (dot >> 8 & 0xffff) as usize;
    let count = map.as_ref().map_or(1, |map| 1 + map.dots.iter().map(|dot| which(*dot)).max().unwrap_or(0));
    if count > MAX_GROUPS {
        return None;
    }
    let mut groups = Vec::new();
    for _ in 0..count {
        groups.push(Group {
            green: Code::read(reader, 256 + LENGTHS + recent.len())?,
            red: Code::read(reader, 256)?,
            blue: Code::read(reader, 256)?,
            alpha: Code::read(reader, 256)?,
            distance: Code::read(reader, 40)?,
        });
    }
    let total = width * height;
    let mut dots: Vec<u32> = Vec::new();
    dots.try_reserve_exact(total).ok()?;
    let mask = map.as_ref().map_or(usize::MAX, |map| (1 << map.bits) - 1);
    let mut group = &groups[0];
    let (mut x, mut y, mut is_far) = (0, 0, true);
    while dots.len() < total {
        // Muda-se de quadradinho ao chegar à ponta dele, ou com uma repetição.
        if let Some(map) = map.as_ref().filter(|_| x & mask == 0 || is_far) {
            group = &groups[which(map.dots[(y >> map.bits) * map.across + (x >> map.bits)])];
        }
        let start = dots.len();
        match group.green.next(reader)? {
            green @ 0..=255 => {
                let (red, blue, alpha) = (group.red.next(reader)?, group.blue.next(reader)?, group.alpha.next(reader)?);
                dots.push((alpha << 24 | red << 16 | green << 8 | blue) as u32);
            }
            code if code < 256 + LENGTHS => {
                let len = number(reader, code - 256);
                let code = group.distance.next(reader)?;
                let far = match number(reader, code) {
                    code @ 1..=120 => {
                        let near = usize::from(NEAR[code - 1]);
                        ((near >> 4) * width + 8).saturating_sub(near & 15).max(1)
                    }
                    code => code - 120,
                };
                let from = start.checked_sub(far)?;
                // Pode repetir-se a si próprio, por isso vai ponto a ponto.
                for index in from..from + len.min(total - start) {
                    dots.push(dots[index]);
                }
            }
            code => dots.push(recent[code - 256 - LENGTHS]),
        }
        if recent_bits > 0 {
            for dot in &dots[start..] {
                recent[(dot.wrapping_mul(0x1e35_a7bd) >> (32 - recent_bits)) as usize] = *dot;
            }
        }
        let len = dots.len() - start;
        (x, is_far) = (x + len, len > 1);
        if x >= width {
            (x, y) = (x % width, y + x / width);
        }
        if reader.is_past_the_end() {
            return None;
        }
    }
    Some(dots)
}

/// Soma cada canal à parte, sem passar para o do lado.
fn add(a: u32, b: u32) -> u32 {
    (a & 0xff00_ff00).wrapping_add(b & 0xff00_ff00) & 0xff00_ff00 | (a & 0x00ff_00ff).wrapping_add(b & 0x00ff_00ff) & 0x00ff_00ff
}

/// A média de cada canal, para baixo.
fn middle(a: u32, b: u32) -> u32 {
    ((a ^ b) & 0xfefe_fefe) / 2 + (a & b)
}

fn each(work: impl Fn(i32) -> i32) -> u32 {
    [24, 16, 8, 0].into_iter().fold(0, |dot, shift| dot | (work(shift).clamp(0, 255) as u32) << shift)
}

/// O que se adivinha para um ponto: `left` é o da esquerda, e de cima vêm o do canto, o
/// de cima e o do outro lado.
#[inline(always)]
fn guess(mode: u32, left: u32, corner: u32, up: u32, next: u32) -> u32 {
    let part = |dot: u32, shift: i32| (dot >> shift & 255) as i32;
    match mode {
        1 => left,
        2 => up,
        3 => next,
        4 => corner,
        5 => middle(middle(left, next), up),
        6 => middle(left, corner),
        7 => middle(left, up),
        8 => middle(corner, up),
        9 => middle(up, next),
        10 => middle(middle(left, corner), middle(up, next)),
        11 => {
            // O que estiver mais perto de esquerda + cima - canto.
            let far = |other: u32| [24, 16, 8, 0].into_iter().map(|shift| (part(other, shift) - part(corner, shift)).abs()).sum::<i32>();
            if far(up) < far(left) { left } else { up }
        }
        12 => each(|shift| part(left, shift) + part(up, shift) - part(corner, shift)),
        13 => {
            let middle = middle(left, up);
            each(|shift| part(middle, shift) + (part(middle, shift) - part(corner, shift)) / 2)
        }
        _ => 0xff00_0000,
    }
}

fn undo_guesses(dots: &mut [u32], width: usize, blocks: &Blocks) {
    let mut left = 0xff00_0000;
    for dot in &mut dots[..width] {
        *dot = add(*dot, left);
        left = *dot;
    }
    for y in 1..dots.len() / width {
        let modes = blocks.row(y);
        // O último ponto da linha usa o primeiro dela como vizinho do outro lado, e é
        // mesmo esse que vem a seguir na memória.
        let (above, row) = dots[(y - 1) * width..].split_at_mut(width);
        let mut left = add(row[0], above[0]);
        row[0] = left;
        for x in 1..width {
            let mode = modes[x >> blocks.bits] >> 8 & 15;
            let next = if x + 1 < width { above[x + 1] } else { row[0] };
            left = add(row[x], guess(mode, left, above[x - 1], above[x], next));
            row[x] = left;
        }
    }
}

fn undo_mix(dots: &mut [u32], width: usize, blocks: &Blocks) {
    let delta = |how: u32, value: u32| (i32::from(how as u8 as i8) * i32::from(value as u8 as i8) >> 5) as u32;
    for (y, row) in dots.chunks_exact_mut(width).enumerate() {
        for (part, mix) in row.chunks_mut(1 << blocks.bits).zip(blocks.row(y)) {
            for dot in part {
                let green = *dot >> 8;
                let red = (*dot >> 16).wrapping_add(delta(*mix, green)) & 255;
                let blue = dot.wrapping_add(delta(mix >> 8, green)).wrapping_add(delta(mix >> 16, red)) & 255;
                *dot = *dot & 0xff00_ff00 | red << 16 | blue;
            }
        }
    }
}
