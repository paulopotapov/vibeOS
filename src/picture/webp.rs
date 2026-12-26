//! WebP: as imagens que quase todos os sites usam. São três formatos num: sem perdas, com
//! perdas, e a transparência à parte.

use alloc::vec::Vec;

use super::bits::Reader;
use super::reel::{After, Script, Shot};
use super::Picture;

mod guess;
mod lossless;
mod lossy;
mod smooth;
mod tables;

#[cfg(target_os = "none")]
core::arch::global_asm!(include_str!("webp/photo.s"), options(raw));

/// Um ficheiro WebP é uma fila de bocados com nome e tamanho.
struct Chunks<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Iterator for Chunks<'a> {
    /// O nome, o conteúdo e onde ele começa.
    type Item = (&'a [u8; 4], &'a [u8], usize);

    fn next(&mut self) -> Option<Self::Item> {
        let (name, rest) = self.data.get(self.at..)?.split_first_chunk::<4>()?;
        let (len, rest) = rest.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        let start = self.at + 8;
        // Os de tamanho ímpar têm mais um byte a seguir.
        self.at = start.saturating_add(len).saturating_add(len % 2);
        Some((name, &rest[..len.min(rest.len())], start))
    }
}

fn chunks(data: &[u8]) -> Option<Chunks<'_>> {
    let is_good = data.starts_with(b"RIFF") && data.get(8..12)? == b"WEBP";
    is_good.then_some(Chunks { data, at: 12 })
}

pub fn decode(data: &[u8], limit: usize) -> Option<Picture> {
    frame(chunks(data)?, limit)
}

/// As imagens de uma que se mexe.
pub fn shots(data: &[u8], most: usize) -> Option<Script> {
    let number = |bytes: &[u8]| bytes.iter().rev().fold(0, |value, byte| value << 8 | usize::from(*byte));
    let mut script = Script::default();
    for (name, content, start) in chunks(data)? {
        match name {
            b"VP8X" if content.len() >= 10 && content[0] & 2 != 0 => (script.width, script.height) = (1 + number(&content[4..7]), 1 + number(&content[7..10])),
            b"ANIM" if content.len() >= 6 => script.plays = number(&content[4..6]) as u32,
            b"ANMF" if content.len() > 16 && script.shots.len() < most => {
                let [x, y, w, h, wait] = [0, 3, 6, 9, 12].map(|at| number(&content[at..at + 3]));
                script.shots.push(Shot {
                    area: [2 * x, 2 * y, 1 + w, 1 + h],
                    wait: wait as u32,
                    after: if content[15] & 1 != 0 { After::Clear } else { After::Keep },
                    is_over: content[15] & 2 == 0,
                    at: start + 16,
                    end: start + content.len(),
                    clear: None,
                });
            }
            _ => {}
        }
    }
    Some(script)
}

pub fn shot(data: &[u8], shot: &Shot, limit: usize) -> Option<Vec<u32>> {
    let picture = frame(Chunks { data: data.get(..shot.end)?, at: shot.at }, limit)?;
    ([picture.width, picture.height] == shot.area[2..]).then_some(picture.pixels)
}

/// Uma imagem: os pontos e, se for das que têm perdas, a transparência antes deles.
fn frame(chunks: Chunks, limit: usize) -> Option<Picture> {
    let mut alpha = None;
    for (name, content, _) in chunks {
        match name {
            b"ALPH" => alpha = Some(content),
            b"VP8L" => return lossless::decode(content, limit),
            b"VP8 " => {
                let photo = lossy::decode(content, limit)?;
                let mut picture = Picture::new(photo.width, photo.height, limit)?;
                color(&photo, &mut picture.pixels);
                if let Some(alpha) = alpha.and_then(|alpha| read_alpha(alpha, photo.width, photo.height)) {
                    picture.pixels.iter_mut().zip(alpha).for_each(|(dot, alpha)| *dot = *dot & 0xff_ffff | u32::from(alpha) << 24);
                }
                return Some(picture);
            }
            _ => {}
        }
    }
    None
}

/// A transparência de cada ponto, escrita como a diferença para os vizinhos.
fn read_alpha(data: &[u8], width: usize, height: usize) -> Option<Vec<u8>> {
    let (how, data) = data.split_first()?;
    let mut alpha: Vec<u8> = match how & 3 {
        0 => data.get(..width * height)?.to_vec(),
        // Aqui vem no verde de uma imagem sem perdas.
        1 => lossless::decode_dots(&mut Reader::new(data), width, height)?.into_iter().map(|dot| (dot >> 8) as u8).collect(),
        _ => return None,
    };
    let filter = how >> 2 & 3;
    for at in if filter == 0 { 0..0 } else { 1..alpha.len() } {
        let (x, y) = (at % width, at / width);
        let guess = match filter {
            _ if y == 0 => alpha[at - 1],
            _ if x == 0 => alpha[at - width],
            1 => alpha[at - 1],
            2 => alpha[at - width],
            _ => (i32::from(alpha[at - 1]) + i32::from(alpha[at - width]) - i32::from(alpha[at - width - 1])).clamp(0, 255) as u8,
        };
        alpha[at] = alpha[at].wrapping_add(guess);
    }
    Some(alpha)
}

/// Junta a luz com as duas partes da cor, que têm um ponto por cada quatro: os que faltam
/// são a média dos quatro mais perto, com mais peso para o mais perto de todos.
fn color(photo: &lossy::Photo, pixels: &mut [u32]) {
    let [light, colors @ ..] = &photo.planes;
    let (wide, tall) = (photo.width.div_ceil(2), photo.done.div_ceil(2));
    // Uma linha de cada cor, com mais um ponto em cada ponta.
    let mut smooth = [(); 2].map(|_| Vec::from_iter(core::iter::repeat_n(0, colors[0].line + 2)));
    for (y, row) in pixels.chunks_exact_mut(photo.width).enumerate().take(photo.done) {
        // A linha de cor mais perto, e a do outro lado.
        let (near, other) = (y / 2, if y % 2 == 0 { (y / 2).saturating_sub(1) } else { (y / 2 + 1).min(tall - 1) });
        for (plane, smooth) in colors.iter().zip(&mut smooth) {
            let line = |y: usize| &plane.dots[y * plane.line..][..plane.line];
            blend(&mut smooth[1..=plane.line], line(near), line(other));
            (smooth[0], smooth[wide + 1]) = (smooth[1], smooth[wide]);
        }
        let [blue, red] = &smooth;
        let lights = &light.dots[y * light.line..][..photo.width];
        for x in mix_many(row, lights, blue, red)..photo.width {
            // Ao longo da linha faz-se o mesmo que se fez entre duas.
            let part = |smooth: &[u16]| i32::from((3 * smooth[1 + x / 2] + smooth[x / 2 + x % 2 * 2] + 8) >> 4);
            row[x] = mix(i32::from(lights[x]), part(blue), part(red));
        }
    }
}

/// A três quartos do caminho entre duas linhas, vezes quatro.
#[cfg(target_os = "none")]
fn blend(out: &mut [u16], near: &[u8], other: &[u8]) {
    unsafe extern "C" {
        fn photo_blend(out: *mut u16, near: *const u8, other: *const u8, count: usize);
    }
    // As linhas de cor têm sempre oito pontos por bloco.
    let count = out.len().min(near.len()).min(other.len()) / 8 * 8;
    if count > 0 {
        unsafe { photo_blend(out.as_mut_ptr(), near.as_ptr(), other.as_ptr(), count) }
    }
}

/// O mesmo que `photo.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn blend(out: &mut [u16], near: &[u8], other: &[u8]) {
    for (out, (near, other)) in out.iter_mut().zip(near.iter().zip(other)) {
        *out = 3 * u16::from(*near) + u16::from(*other);
    }
}

/// Os primeiros pontos de uma linha, oito de cada vez. Diz quantos fez.
#[cfg(target_os = "none")]
fn mix_many(row: &mut [u32], lights: &[u8], blue: &[u16], red: &[u16]) -> usize {
    unsafe extern "C" {
        fn photo_row(dots: *mut u32, lights: *const u8, blue: *const u16, red: *const u16, count: usize);
    }
    let count = row.len().min(lights.len()) / 8 * 8;
    if count == 0 || blue.len().min(red.len()) < count / 2 + 2 {
        return 0;
    }
    unsafe { photo_row(row.as_mut_ptr(), lights.as_ptr(), blue.as_ptr().add(1), red.as_ptr().add(1), count) }
    count
}

#[cfg(not(target_os = "none"))]
fn mix_many(_: &mut [u32], _: &[u8], _: &[u16], _: &[u16]) -> usize {
    0
}

/// Da luz e das duas cores para vermelho, verde e azul, como na televisão: a luz vai de 16
/// a 235, e as cores andam à volta de 128. Os números têm 14 bits depois da vírgula.
fn mix(light: i32, blue: i32, red: i32) -> u32 {
    let light = light * 19_077 >> 8;
    let part = |value: i32| (value >> 6).clamp(0, 255) as u32;
    let r = part(light + (red * 26_149 >> 8) - 14_234);
    let g = part(light - (blue * 6_419 >> 8) - (red * 13_320 >> 8) + 8_708);
    let b = part(light + (blue * 33_050 >> 8) - 17_685);
    0xff00_0000 | r << 16 | g << 8 | b
}
